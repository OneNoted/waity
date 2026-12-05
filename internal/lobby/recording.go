package lobby

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"os"

	"github.com/gigantino/waity/internal/mc"
)

const (
	PhaseConfiguration = 1
	PhasePlay          = 2
)

type Packet struct {
	Phase byte
	ID    int32
	Body  []byte
}

func SaveRecording(path string, packets []Packet) error {
	var out bytes.Buffer
	for _, p := range packets {
		out.WriteByte(p.Phase)
		out.Write(mc.AppendVarInt(nil, p.ID))
		out.Write(mc.AppendVarInt(nil, int32(len(p.Body))))
		out.Write(p.Body)
	}
	return os.WriteFile(path, out.Bytes(), 0o644)
}

func ParseRecording(raw []byte) ([]Packet, error) {
	var packets []Packet
	r := bytes.NewReader(raw)
	for {
		phase, err := r.ReadByte()
		if errors.Is(err, io.EOF) {
			return packets, nil
		}
		if err != nil {
			return nil, err
		}
		id, err := mc.ReadVarInt(r)
		if err != nil {
			return nil, err
		}
		size, err := mc.ReadVarInt(r)
		if err != nil {
			return nil, err
		}
		if size < 0 || int(size) > r.Len() {
			return nil, mc.ErrTooLong
		}
		body := make([]byte, size)
		io.ReadFull(r, body)
		packets = append(packets, Packet{Phase: phase, ID: id, Body: body})
	}
}

func Trim(packets []Packet) ([]Packet, error) {
	var course Course
	if err := json.Unmarshal(courseJSON, &course); err != nil {
		return nil, err
	}
	var kept []Packet
	seenTime := false
	for _, p := range packets {
		switch p.Phase {
		case PhaseConfiguration:
			if p.ID == configFinish || p.ID == configKeepAlive || p.ID == configPing {
				continue
			}
		case PhasePlay:
			switch p.ID {
			case outKeepAlive, outPing, outSystemChat, outPlayerInfoUpdate, outCommands, outMoveEntityPos,
				outPositionSync, outPlayerPosition, outWaypoint, outDisconnect, outServerData:
				continue
			case outSetTime:
				if seenTime {
					continue
				}
				seenTime = true
			case outChunk:
				if len(p.Body) < 8 || !course.keepsChunk(int32(binary.BigEndian.Uint32(p.Body)), int32(binary.BigEndian.Uint32(p.Body[4:]))) {
					continue
				}
			}
		}
		kept = append(kept, p)
	}
	return kept, nil
}
