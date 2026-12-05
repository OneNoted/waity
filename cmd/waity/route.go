package main

import (
	"bufio"
	"errors"
	"io"
	"log"
	"net"
	"time"

	"github.com/gigantino/waity/internal/mc"
)

var errNotJoining = errors.New("neither a status ping nor a login")

type arrival struct {
	next     int32
	protocol int32
	name     string
}

type tap struct {
	io.Reader
	read []byte
	done bool
}

func (t *tap) Read(p []byte) (int, error) {
	n, err := t.Reader.Read(p)
	if !t.done {
		t.read = append(t.read, p[:n]...)
	}
	return n, err
}

func readArrival(r *bufio.Reader) (arrival, error) {
	id, body, err := mc.ReadPacket(r, 2048)
	if err != nil {
		return arrival{}, err
	}
	if id != 0 {
		return arrival{}, errNotJoining
	}
	handshake, err := mc.ParseHandshake(body)
	if err != nil {
		return arrival{}, err
	}
	a := arrival{next: handshake.Next, protocol: handshake.Protocol}
	switch a.next {
	case mc.NextStatus:
		return a, nil
	case mc.NextLogin, mc.NextTransfer:
	default:
		return a, errNotJoining
	}
	id, body, err = mc.ReadPacket(r, 2048)
	if err != nil {
		return a, err
	}
	if id != 0 {
		return a, errNotJoining
	}
	a.name, err = mc.ReadString(body, 64)
	return a, err
}

func (g *gate) accept(listener net.Listener) {
	for {
		conn, err := listener.Accept()
		if errors.Is(err, net.ErrClosed) {
			return
		}
		if err != nil {
			time.Sleep(100 * time.Millisecond)
			continue
		}
		go g.handle(conn)
	}
}

func (g *gate) handle(client net.Conn) {
	defer client.Close()
	client.SetDeadline(time.Now().Add(5 * time.Second))
	up := g.Up()
	seen := &tap{Reader: client}
	r := bufio.NewReader(seen)
	a, err := readArrival(r)
	seen.done = true

	switch {
	case up && (err != nil || a.next != mc.NextTransfer || g.lobby.Sent(a.name) || !g.Allowed(a.name)):
		client.SetDeadline(time.Time{})
		forward(client, g.cfg.backend, seen.read)
	case up:
		log.Printf("waity: %s is visiting the lobby", a.name)
		g.lobby.Serve(client, r, a.name, a.protocol, true)
	case err != nil:
	case a.next == mc.NextStatus:
		g.status(client, r, a.protocol)
	case !g.Allowed(a.name):
		mc.Kick(client, g.cfg.denied)
	default:
		g.lobby.Serve(client, r, a.name, a.protocol, false)
	}
}

func forward(client net.Conn, backend string, replay []byte) {
	server, err := net.DialTimeout("tcp", backend, 3*time.Second)
	if err != nil {
		return
	}
	defer server.Close()
	if _, err := server.Write(append(mc.ProxyHeader(client.RemoteAddr(), client.LocalAddr()), replay...)); err != nil {
		return
	}
	done := make(chan struct{}, 2)
	go func() { io.Copy(server, client); done <- struct{}{} }()
	go func() { io.Copy(client, server); done <- struct{}{} }()
	<-done
	client.Close()
	server.Close()
	<-done
}
