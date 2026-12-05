package main

import (
	"bufio"
	"encoding/base64"
	"encoding/json"
	"io"
	"net"
	"os"
	"path/filepath"

	"github.com/gigantino/waity/internal/mc"
)

func (g *gate) status(conn net.Conn, r *bufio.Reader, protocol int32) {
	for {
		id, body, err := mc.ReadPacket(r, 64)
		if err != nil {
			return
		}
		switch id {
		case 0:
			status := map[string]any{
				"version": map[string]any{"name": g.cfg.version, "protocol": protocol},
				"players": map[string]any{"max": g.cfg.maxPlayers, "online": 0},
				"description": mc.Text{Extra: []mc.Text{
					{Text: g.cfg.name, Color: "white", Bold: true},
					{Text: " is asleep. Join to wake it up.\n", Color: "green"},
					{Text: g.cfg.description, Color: "gray"},
				}},
			}
			if icon, err := os.ReadFile(filepath.Join(g.cfg.dir, "server-icon.png")); err == nil {
				status["favicon"] = "data:image/png;base64," + base64.StdEncoding.EncodeToString(icon)
			}
			reply, _ := json.Marshal(status)
			if mc.WritePacket(conn, 0, mc.AppendString(nil, string(reply))) != nil {
				return
			}
		case 1:
			payload, _ := io.ReadAll(body)
			mc.WritePacket(conn, 1, payload)
			return
		default:
			return
		}
	}
}
