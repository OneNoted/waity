package main

import (
	"bufio"
	"bytes"
	"encoding/binary"
	"errors"
	"flag"
	"io"
	"log"
	"math"
	"net"
	"time"

	"github.com/gigantino/waity/internal/lobby"
	"github.com/gigantino/waity/internal/mc"
)

const packetLimit = 1 << 24

type client struct {
	conn    net.Conn
	r       *bufio.Reader
	packets []lobby.Packet
}

func main() {
	addr := flag.String("addr", "127.0.0.1:25572", "offline-mode server to record")
	name := flag.String("name", "Recorder", "player name to join as")
	out := flag.String("out", "internal/lobby/world/lobby.rec", "file to write the clientbound packets to")
	seconds := flag.Int("seconds", 30, "how long to stay connected, long enough for every chunk to arrive")
	flag.Parse()
	log.SetFlags(0)

	conn, err := net.DialTimeout("tcp", *addr, 5*time.Second)
	if err != nil {
		log.Fatal(err)
	}
	defer conn.Close()
	c := &client{conn: conn, r: bufio.NewReader(conn)}
	host, _, _ := net.SplitHostPort(*addr)

	c.send(0, mc.AppendHandshake(nil, lobby.Protocol, host, 25565, mc.NextLogin))
	c.send(0, append(mc.AppendString(nil, *name), make([]byte, 16)...))
	c.login()
	c.configure()
	c.play(time.Duration(*seconds) * time.Second)

	kept, err := lobby.Trim(c.packets)
	if err != nil {
		log.Fatal(err)
	}
	if err := lobby.SaveRecording(*out, kept); err != nil {
		log.Fatal(err)
	}
	log.Printf("recorded %d packets, kept the %d the lobby replays in %s", len(c.packets), len(kept), *out)
}

func (c *client) send(id int32, body []byte) {
	if err := mc.WritePacket(c.conn, id, body); err != nil {
		log.Fatal(err)
	}
}

func (c *client) read() (int32, []byte) {
	id, body, err := mc.ReadPacket(c.r, packetLimit)
	if err != nil {
		log.Fatal(err)
	}
	raw, _ := io.ReadAll(body)
	return id, raw
}

func (c *client) login() {
	for {
		id, body := c.read()
		switch id {
		case 0:
			log.Fatalf("kicked during login: %s", body)
		case 2:
			c.send(3, nil)
			return
		case 3:
			log.Fatal("server enabled compression; set network-compression-threshold=-1")
		}
	}
}

func (c *client) configure() {
	info := mc.AppendString(nil, "en_us")
	info = append(info, 16)
	info = mc.AppendVarInt(info, 0)
	info = append(info, 1, 0x7f)
	info = mc.AppendVarInt(info, 1)
	info = append(info, 0, 1)
	info = mc.AppendVarInt(info, 0)
	c.send(0, info)

	for {
		id, body := c.read()
		c.packets = append(c.packets, lobby.Packet{Phase: lobby.PhaseConfiguration, ID: id, Body: body})
		switch id {
		case 2:
			log.Fatalf("kicked during configuration: %s", body)
		case 3:
			c.send(3, nil)
			return
		case 4:
			c.send(4, body)
		case 5:
			c.send(5, body)
		case 15:
			c.send(7, body)
		}
	}
}

func (c *client) play(stay time.Duration) {
	end := time.Now().Add(stay)
	for time.Now().Before(end) {
		c.conn.SetReadDeadline(end)
		id, body, err := mc.ReadPacket(c.r, packetLimit)
		var timeout net.Error
		if errors.As(err, &timeout) && timeout.Timeout() {
			continue
		}
		if err != nil {
			log.Fatal(err)
		}
		raw, _ := io.ReadAll(body)
		c.packets = append(c.packets, lobby.Packet{Phase: lobby.PhasePlay, ID: id, Body: raw})
		switch id {
		case 32:
			log.Fatalf("kicked: %s", raw)
		case 45:
			c.send(28, raw)
		case 62:
			c.send(45, raw)
		case 11:
			c.send(11, binary.BigEndian.AppendUint32(nil, math.Float32bits(64)))
		case 73:
			r := bytes.NewReader(raw)
			teleport, _ := mc.ReadVarInt(r)
			var change struct {
				Position, Delta [3]float64
				Yaw, Pitch      float32
			}
			binary.Read(r, binary.BigEndian, &change)
			confirm := mc.AppendVarInt(nil, teleport)
			confirm, _ = binary.Append(confirm, binary.BigEndian, change.Position)
			confirm, _ = binary.Append(confirm, binary.BigEndian, [2]float32{change.Yaw, change.Pitch})
			c.send(0, confirm)
			c.send(44, nil)
		}
	}
}
