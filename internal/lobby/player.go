package lobby

import (
	"io"
	"net"
	"time"
)

type stage uint8

const (
	waiting stage = iota
	visiting
	leaving
	gone
)

type position struct {
	x, y, z    float64
	yaw, pitch float32
	onGround   bool
}

type player struct {
	profile    Profile
	entity     int32
	conn       net.Conn
	encrypted  io.Writer
	out        chan []byte
	at         position
	checkpoint int
	teleport   int32
	pending    int32
	stage      stage
}

func (p *player) write() {
	for data := range p.out {
		p.conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
		if _, err := p.encrypted.Write(data); err != nil {
			p.conn.Close()
			for range p.out {
			}
			return
		}
	}
}
