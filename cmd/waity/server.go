package main

import (
	"context"
	"embed"
	"io/fs"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"syscall"
	"time"

	"github.com/gigantino/waity/internal/lobby"
	"github.com/gigantino/waity/internal/mc"
	"github.com/gigantino/waity/internal/players"
	"github.com/gigantino/waity/internal/whitelist"
)

const (
	poll  = 5 * time.Second
	grace = 2 * time.Minute
)

//go:embed pack
var pack embed.FS

type gate struct {
	cfg   config
	lobby *lobby.Lobby
	up    atomic.Bool
	wake  chan string
	shown *players.Count
}

func (g *gate) Up() bool {
	return g.up.Load()
}

func (g *gate) Held() bool {
	if g.cfg.hold == "" {
		return false
	}
	_, err := os.Stat(g.cfg.hold)
	return err == nil
}

func (g *gate) Allowed(name string) bool {
	entries, err := whitelist.Load(filepath.Join(g.cfg.dir, "whitelist.json"))
	if err != nil {
		log.Printf("waity: whitelist: %v", err)
		return false
	}
	return whitelist.HasName(entries, name)
}

func (g *gate) Wake(name string) {
	select {
	case g.wake <- name:
	default:
	}
}

func (g *gate) supervise(ctx context.Context) {
	ticker := time.NewTicker(poll)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			if g.cfg.players != "" {
				os.Remove(g.cfg.players)
			}
			return
		case name := <-g.wake:
			if g.Held() {
				log.Printf("waity: %s joined, staying lobby-only while %s exists", name, g.cfg.hold)
				continue
			}
			log.Printf("waity: %s joined, starting the server", name)
		case <-ticker.C:
			g.report(0)
			if g.lobby.Count() == 0 || g.Held() {
				continue
			}
			log.Print("waity: players are waiting in the lobby, starting the server")
		}
		g.serve(ctx)
		if ctx.Err() != nil {
			return
		}
	}
}

func (g *gate) serve(ctx context.Context) {
	if err := g.installPack(); err != nil {
		log.Printf("waity: cannot install the /lobby data pack: %v", err)
	}
	cmd := exec.Command(filepath.Join(g.cfg.dir, "start.sh"))
	cmd.Dir = g.cfg.dir
	cmd.Stdout = os.Stdout
	cmd.Stderr = os.Stderr
	if err := cmd.Start(); err != nil {
		log.Printf("waity: cannot start the server: %v", err)
		time.Sleep(5 * time.Second)
		return
	}
	exited := make(chan error, 1)
	go func() { exited <- cmd.Wait() }()
	tipping, quiet := context.WithCancel(ctx)
	defer quiet()
	defer func() {
		g.up.Store(false)
		g.lobby.Follow()
	}()

	started := time.Now()
	lastBusy := started
	ticker := time.NewTicker(poll)
	defer ticker.Stop()

	for {
		select {
		case err := <-exited:
			log.Printf("waity: server exited on its own: %v", err)
			return
		case <-ctx.Done():
			log.Print("waity: shutting down, stopping the server")
			stop(cmd, exited)
			return
		case <-ticker.C:
			online, err := mc.Online(g.cfg.backend, 5*time.Second)
			if !g.Up() {
				if err == nil {
					lastBusy = time.Now()
					g.up.Store(true)
					select {
					case <-g.wake:
					default:
					}
					go g.tip(tipping)
					log.Printf("waity: server is up after %s", time.Since(started).Round(time.Second))
				} else if time.Since(started) >= g.cfg.boot {
					log.Printf("waity: server did not come up within %s, stopping it", g.cfg.boot)
					stop(cmd, exited)
					return
				} else {
					g.report(0)
					continue
				}
			}
			if err == nil {
				g.report(online)
			}
			waiting := g.lobby.Count()
			if moved := g.lobby.Follow(); moved > 0 {
				log.Printf("waity: moved %d player(s) from the lobby to the server", moved)
			}
			if (err == nil && online > 0) || waiting > 0 {
				lastBusy = time.Now()
				continue
			}
			if time.Since(lastBusy) >= g.cfg.idle {
				log.Printf("waity: nobody online for %s, stopping the server", g.cfg.idle)
				g.up.Store(false)
				stop(cmd, exited)
				return
			}
		}
	}
}

func (g *gate) report(server int) {
	if g.cfg.players == "" {
		return
	}
	now := players.Count{Up: g.Up(), Server: server, Lobby: g.lobby.Count()}
	if g.shown != nil && *g.shown == now {
		return
	}
	if err := players.Save(g.cfg.players, now); err != nil {
		log.Printf("waity: cannot write the player count: %v", err)
		return
	}
	g.shown = &now
}

func stop(cmd *exec.Cmd, exited <-chan error) {
	cmd.Process.Signal(syscall.SIGTERM)
	select {
	case <-exited:
	case <-time.After(grace):
		log.Printf("waity: server ignored SIGTERM for %s, killing it", grace)
		cmd.Process.Kill()
		<-exited
	}
}

func (g *gate) installPack() error {
	level := g.cfg.level
	if level == "" {
		level = "world"
	}
	target := filepath.Join(g.cfg.dir, level, "datapacks", "waity")
	address := strings.NewReplacer("{host}", g.cfg.public, "{port}", strconv.Itoa(int(g.cfg.port)))
	return fs.WalkDir(pack, "pack", func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		to := filepath.Join(target, strings.TrimPrefix(path, "pack"))
		if entry.IsDir() {
			return os.MkdirAll(to, 0o755)
		}
		raw, err := pack.ReadFile(path)
		if err != nil {
			return err
		}
		return os.WriteFile(to, []byte(address.Replace(string(raw))), 0o644)
	})
}
