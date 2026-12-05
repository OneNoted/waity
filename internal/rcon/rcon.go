package rcon

import (
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"time"

	"github.com/gigantino/waity/internal/props"
)

const (
	typeLogin   = 3
	typeCommand = 2
)

var ErrAuth = errors.New("rcon: wrong password")

type Target struct {
	Addr     string
	Password string
}

func FromProperties(path string) (Target, error) {
	values, err := props.Load(path)
	if err != nil {
		return Target{}, err
	}
	if values["enable-rcon"] != "true" || values["rcon.password"] == "" {
		return Target{}, errors.New("rcon: server.properties needs enable-rcon=true and an rcon.password")
	}
	port := values["rcon.port"]
	if port == "" {
		port = "25575"
	}
	return Target{Addr: "127.0.0.1:" + port, Password: values["rcon.password"]}, nil
}

type Session struct {
	conn    net.Conn
	timeout time.Duration
	next    int32
}

func (t Target) Open(timeout time.Duration) (*Session, error) {
	conn, err := net.DialTimeout("tcp", t.Addr, timeout)
	if err != nil {
		return nil, err
	}
	conn.SetDeadline(time.Now().Add(timeout))
	if err := send(conn, 1, typeLogin, t.Password); err != nil {
		conn.Close()
		return nil, err
	}
	id, _, err := receive(conn)
	if err != nil {
		conn.Close()
		return nil, err
	}
	if id == -1 {
		conn.Close()
		return nil, ErrAuth
	}
	return &Session{conn: conn, timeout: timeout, next: 2}, nil
}

func (s *Session) Run(command string) (string, error) {
	s.conn.SetDeadline(time.Now().Add(s.timeout))
	if err := send(s.conn, s.next, typeCommand, command); err != nil {
		return "", err
	}
	s.next++
	_, body, err := receive(s.conn)
	return body, err
}

func (s *Session) Close() error {
	return s.conn.Close()
}

func (t Target) Exec(command string, timeout time.Duration) (string, error) {
	session, err := t.Open(timeout)
	if err != nil {
		return "", err
	}
	defer session.Close()
	return session.Run(command)
}

func send(w io.Writer, id, kind int32, body string) error {
	frame := make([]byte, 0, 14+len(body))
	frame = binary.LittleEndian.AppendUint32(frame, uint32(10+len(body)))
	frame = binary.LittleEndian.AppendUint32(frame, uint32(id))
	frame = binary.LittleEndian.AppendUint32(frame, uint32(kind))
	frame = append(frame, body...)
	frame = append(frame, 0, 0)
	_, err := w.Write(frame)
	return err
}

func receive(r io.Reader) (int32, string, error) {
	var head [12]byte
	if _, err := io.ReadFull(r, head[:]); err != nil {
		return 0, "", err
	}
	length := int(binary.LittleEndian.Uint32(head[0:4]))
	if length < 10 || length > 1<<16 {
		return 0, "", fmt.Errorf("rcon: bad frame length %d", length)
	}
	rest := make([]byte, length-8)
	if _, err := io.ReadFull(r, rest); err != nil {
		return 0, "", err
	}
	id := int32(binary.LittleEndian.Uint32(head[4:8]))
	return id, string(rest[:len(rest)-2]), nil
}
