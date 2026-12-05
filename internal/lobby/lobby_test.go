package lobby

import (
	"bufio"
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha1"
	"crypto/x509"
	"encoding/hex"
	"io"
	"net"
	"testing"
	"time"

	"github.com/gigantino/waity/internal/mc"
)

type received struct {
	id   int32
	body []byte
}

type bot struct {
	t      *testing.T
	w      io.Writer
	inbox  chan received
	chunks int
}

func profileFor(name string) Profile {
	sum := sha1.Sum([]byte(name))
	return Profile{ID: [16]byte(sum[:16]), Name: name}
}

type home struct {
	up, held bool
	woken    chan string
}

func (h *home) Up() bool            { return h.up }
func (h *home) Held() bool          { return h.held }
func (h *home) Allowed(string) bool { return true }
func (h *home) Wake(name string)    { h.woken <- name }

func newLobby(t *testing.T) *Lobby {
	t.Helper()
	l, err := New(Options{Name: "Example", Host: "play.example", Port: 25565, Home: &home{up: true, woken: make(chan string, 8)}})
	if err != nil {
		t.Fatal(err)
	}
	l.auth = func(name, hash string) (Profile, error) { return profileFor(name), nil }
	return l
}

func join(t *testing.T, l *Lobby, name string) *bot {
	t.Helper()
	return enter(t, l, name, false)
}

func enter(t *testing.T, l *Lobby, name string, visiting bool) *bot {
	t.Helper()
	client, server := net.Pipe()
	t.Cleanup(func() { client.Close() })
	go l.Serve(server, bufio.NewReader(server), name, Protocol, visiting)

	r := bufio.NewReader(client)
	id, body, err := mc.ReadPacket(r, packetLimit)
	if err != nil || id != loginHello {
		t.Fatalf("hello: id %d, err %v", id, err)
	}
	mc.ReadString(body, 20)
	field := func() []byte {
		size, _ := mc.ReadVarInt(body)
		raw := make([]byte, size)
		io.ReadFull(body, raw)
		return raw
	}
	parsed, err := x509.ParsePKIXPublicKey(field())
	if err != nil {
		t.Fatal(err)
	}
	public := parsed.(*rsa.PublicKey)
	challenge := field()

	secret := make([]byte, 16)
	rand.Read(secret)
	seal := func(plain []byte) []byte {
		sealed, _ := rsa.EncryptPKCS1v15(rand.Reader, public, plain)
		return append(mc.AppendVarInt(nil, int32(len(sealed))), sealed...)
	}
	go client.Write(mc.Frame(loginKey, append(seal(secret), seal(challenge)...)))

	block, _ := aes.NewCipher(secret)
	b := &bot{t: t, w: cipher.StreamWriter{S: newCFB8(block, secret, false), W: client}, inbox: make(chan received, 4096)}
	r = bufio.NewReader(cipher.StreamReader{S: newCFB8(block, secret, true), R: r})

	if id, _, err := mc.ReadPacket(r, packetLimit); err != nil || id != loginFinished {
		t.Fatalf("login finished: id %d, err %v", id, err)
	}
	b.send(loginAcknowledged, nil)
	for {
		id, _, err := mc.ReadPacket(r, packetLimit)
		if err != nil {
			t.Fatal(err)
		}
		if id == configFinish {
			break
		}
	}
	b.send(configFinish, nil)

	go func() {
		for {
			id, body, err := mc.ReadPacket(r, packetLimit)
			if err != nil {
				close(b.inbox)
				return
			}
			raw, _ := io.ReadAll(body)
			b.inbox <- received{id, raw}
		}
	}()
	return b
}

func (b *bot) send(id int32, body []byte) {
	b.w.Write(mc.Frame(id, body))
}

func (b *bot) await(what string, id int32, contains []byte) []byte {
	b.t.Helper()
	timeout := time.After(5 * time.Second)
	for {
		select {
		case p, open := <-b.inbox:
			if !open {
				b.t.Fatalf("connection closed while waiting for %s", what)
			}
			if p.id == outChunk {
				b.chunks++
			}
			if p.id == id && bytes.Contains(p.body, contains) {
				return p.body
			}
		case <-timeout:
			b.t.Fatalf("never received %s", what)
		}
	}
}

func TestPlayersShareTheLobby(t *testing.T) {
	l := newLobby(t)
	alex := join(t, l, "Alex")
	alex.await("the world login", outLogin, nil)
	if name := <-l.opts.Home.(*home).woken; name != "Alex" {
		t.Fatalf("%s woke the server", name)
	}
	alex.await("the spawn teleport", outPlayerPosition, doubles(nil, 0.5, 65, 0.5))
	if alex.chunks == 0 || alex.chunks > 400 {
		t.Fatalf("alex received %d chunks", alex.chunks)
	}

	steve := join(t, l, "Steve")
	steveID := profileFor("Steve").ID
	alex.await("steve in the tab list", outPlayerInfoUpdate, []byte("Steve"))
	alex.await("steve's body", outAddEntity, steveID[:])
	steve.await("alex's body", outAddEntity, []byte{0x9f, 0x01})

	steve.send(inAcceptTeleport, mc.AppendVarInt(nil, 1))
	steve.send(inMovePos, append(doubles(nil, 3, 65, 4), 1))
	alex.await("steve's movement", outPositionSync, doubles(nil, 3, 65, 4))

	steve.send(inChat, mc.AppendString(nil, "hello there"))
	alex.await("steve's chat line", outSystemChat, []byte("hello there"))
	alex.await("the lobby music", outSound, []byte("block.note_block.bass"))

	steve.send(inMovePos, append(doubles(nil, 3, 40, 4), 0))
	steve.await("the fall rescue", outPlayerPosition, doubles(nil, 0.5, 65, 0.5))

	if moved := l.Follow(); moved != 2 {
		t.Fatalf("transferred %d players", moved)
	}
	alex.await("the transfer", outTransfer, []byte("play.example"))
	steve.await("the transfer", outTransfer, []byte("play.example"))
}

func TestVisitorsStayUntilTheyAskToGoBack(t *testing.T) {
	l := newLobby(t)
	alex := enter(t, l, "Alex", true)
	alex.await("the visitor notice", outSystemChat, []byte("/back"))
	select {
	case name := <-l.opts.Home.(*home).woken:
		t.Fatalf("visitor %s woke the server", name)
	default:
	}
	if moved := l.Follow(); moved != 0 || l.Sent("alex") {
		t.Fatalf("a visitor was moved out (%d)", moved)
	}
	alex.send(inChatCommand, mc.AppendString(nil, "back"))
	alex.await("the way back", outTransfer, []byte("play.example"))
	if !l.Sent("ALEX") || l.Sent("alex") {
		t.Fatal("alex is not reported exactly once as on the way to the server")
	}
}

func TestCheckpointChangesWhereAFallLands(t *testing.T) {
	l := newLobby(t)
	alex := join(t, l, "Alex")
	alex.send(inAcceptTeleport, mc.AppendVarInt(nil, 1))

	checkpoint := l.course.Checkpoints[0].Respawn
	alex.send(inMovePos, append(doubles(nil, checkpoint[0], checkpoint[1], checkpoint[2]), 1))
	alex.await("the checkpoint notice", outActionBar, []byte("Checkpoint 1 of"))
	alex.send(inMovePos, append(doubles(nil, checkpoint[0], 30, checkpoint[2]), 0))
	alex.await("the rescue to the checkpoint", outPlayerPosition, doubles(nil, checkpoint[0], checkpoint[1], checkpoint[2]))
}

func TestPacketsMatchARealServer(t *testing.T) {
	walker := Profile{Name: "Walker"}
	hex.Decode(walker.ID[:], []byte("53f8dbbade2a382f82f1a4560a3c07d5"))
	at := position{x: 0.5, y: -63, z: 0.5}
	for name, pair := range map[string][2]string{
		"player info":   {hex.EncodeToString(playerInfoPacket(walker, 0)[2:]), "ff0153f8dbbade2a382f82f1a4560a3c07d50657616c6b65720000020100000001"},
		"add entity":    {hex.EncodeToString(addPlayerPacket(10, walker.ID, at)[2:]), "0a53f8dbbade2a382f82f1a4560a3c07d59f013fe0000000000000c04f8000000000003fe00000000000000000000000"},
		"position sync": {hex.EncodeToString(positionSyncPacket(10, at)[2:]), "0a003fe0000000000000c04f8000000000003fe0000000000000000000000000000000"},
		"remove entity": {hex.EncodeToString(removeEntityPacket(10)[2:]), "010a"},
		"info remove":   {hex.EncodeToString(playerInfoRemovePacket(walker.ID)[2:]), "0153f8dbbade2a382f82f1a4560a3c07d5"},
	} {
		if pair[0] != pair[1] {
			t.Errorf("%s\n got %s\nwant %s", name, pair[0], pair[1])
		}
	}
}

func TestServerHashMatchesKnownDigests(t *testing.T) {
	for name, want := range map[string]string{
		"Notch": "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48",
		"jeb_":  "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1",
		"simon": "88e16a1019277b15d58faf0541e11910eb756f6",
	} {
		if got := serverHash([]byte(name)); got != want {
			t.Errorf("%s: got %s, want %s", name, got, want)
		}
	}
}
