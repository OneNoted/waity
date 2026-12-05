package mc

import (
	"encoding/json"
	"io"
)

type Text struct {
	Text  string `json:"text"`
	Color string `json:"color,omitempty"`
	Bold  bool   `json:"bold,omitempty"`
	Extra []Text `json:"extra,omitempty"`
}

func Kick(w io.Writer, reason Text) {
	raw, _ := json.Marshal(reason)
	WritePacket(w, 0, AppendString(nil, string(raw)))
}
