package main

import (
	"bufio"
	"net"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gigantino/waity/internal/lobby"
	"github.com/gigantino/waity/internal/mc"
	"github.com/gigantino/waity/internal/whitelist"
)

func open(t *testing.T, backend string, up bool) (*gate, func(next int32, name string) net.Conn) {
	t.Helper()
	dir := t.TempDir()
	if err := whitelist.Save(filepath.Join(dir, "whitelist.json"), []whitelist.Entry{{UUID: "0", Name: "Steve"}}); err != nil {
		t.Fatal(err)
	}
	g := &gate{wake: make(chan string, 1), cfg: config{
		dir: dir, backend: backend, name: "Example", version: "Paper", maxPlayers: 20,
		denied: mc.Text{Text: "You are not whitelisted."},
	}}
	g.up.Store(up)
	var err error
	if g.lobby, err = lobby.New(lobby.Options{Name: "Example", Host: "play.example", Port: 25565, Denied: g.cfg.denied, Home: g}); err != nil {
		t.Fatal(err)
	}
	front, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { front.Close() })
	go g.accept(front)

	return g, func(next int32, name string) net.Conn {
		conn, err := net.Dial("tcp", front.Addr().String())
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { conn.Close() })
		conn.SetDeadline(time.Now().Add(3 * time.Second))
		mc.WritePacket(conn, 0, mc.AppendHandshake(nil, lobby.Protocol, "play.example", 25565, next))
		if next == mc.NextStatus {
			mc.WritePacket(conn, 0, nil)
		} else {
			mc.WritePacket(conn, 0, mc.AppendString(nil, name))
		}
		return conn
	}
}

func reply(conn net.Conn) (int32, string) {
	id, body, err := mc.ReadPacket(bufio.NewReader(conn), 1<<16)
	if err != nil {
		return -1, err.Error()
	}
	text, _ := mc.ReadString(body, 1<<16)
	return id, text
}

func TestSleepingServerAnswersForItself(t *testing.T) {
	g, arrive := open(t, "127.0.0.1:1", false)

	if id, status := reply(arrive(mc.NextStatus, "")); id != 0 || !strings.Contains(status, `"protocol":777`) || !strings.Contains(status, "asleep") {
		t.Fatalf("server list reply %d: %s", id, status)
	}
	if id, kick := reply(arrive(mc.NextLogin, "Herobrine")); id != 0 || !strings.Contains(kick, "not whitelisted") {
		t.Fatalf("stranger got %d: %s", id, kick)
	}
	if id, _ := reply(arrive(mc.NextLogin, "steve")); id != 1 {
		t.Fatalf("the lobby did not start a login for a whitelisted player: %d", id)
	}
	select {
	case name := <-g.wake:
		t.Fatalf("%s woke the server without logging in", name)
	case <-time.After(200 * time.Millisecond):
	}
}

func TestRunningServerGetsEveryoneExceptLobbyVisitors(t *testing.T) {
	backend, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer backend.Close()
	reached := make(chan string, 2)
	go func() {
		for {
			conn, err := backend.Accept()
			if err != nil {
				return
			}
			raw := make([]byte, 512)
			n := 0
			for !strings.Contains(string(raw[:n]), "Steve") {
				more, err := conn.Read(raw[n:])
				if err != nil {
					break
				}
				n += more
			}
			reached <- string(raw[:n])
			conn.Close()
		}
	}()
	_, arrive := open(t, backend.Addr().String(), true)

	arrive(mc.NextLogin, "Steve")
	select {
	case got := <-reached:
		if !strings.HasPrefix(got, "PROXY TCP4 ") || !strings.Contains(got, "play.example") || !strings.Contains(got, "Steve") {
			t.Fatalf("the server received %q", got)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("a normal join never reached the server")
	}

	if id, _ := reply(arrive(mc.NextTransfer, "Steve")); id != 1 {
		t.Fatalf("the lobby did not start a login for the visitor: %d", id)
	}
	select {
	case got := <-reached:
		t.Fatalf("the visitor reached the server: %q", got)
	default:
	}
}

func TestLobbyCommandPackPointsAtThePublicAddress(t *testing.T) {
	g := &gate{cfg: config{dir: t.TempDir(), level: "realm", public: "play.example", port: 25577}}
	for range 2 {
		if err := g.installPack(); err != nil {
			t.Fatal(err)
		}
	}
	function, err := os.ReadFile(filepath.Join(g.cfg.dir, "realm/datapacks/waity/data/waity/function/lobby.mcfunction"))
	if err != nil || !strings.Contains(string(function), "transfer play.example 25577 @s") {
		t.Fatalf("lobby function: %q, %v", function, err)
	}
}
