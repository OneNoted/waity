package lobby

import (
	"encoding/binary"
	"unicode/utf16"
	"unicode/utf8"
)

type component struct {
	Text      string
	Translate string
	Color     string
	With      []string
}

func (c component) nbt() []byte {
	out := []byte{0x0a}
	out = nbtString(out, "text", c.Text, c.Translate == "")
	out = nbtString(out, "translate", c.Translate, false)
	out = nbtString(out, "color", c.Color, false)
	if len(c.With) > 0 {
		out = append(out, 0x09)
		out = nbtName(out, "with")
		out = append(out, 0x08)
		out = binary.BigEndian.AppendUint32(out, uint32(len(c.With)))
		for _, arg := range c.With {
			out = nbtName(out, arg)
		}
	}
	return append(out, 0x00)
}

func nbtString(out []byte, name, value string, always bool) []byte {
	if value == "" && !always {
		return out
	}
	out = append(out, 0x08)
	out = nbtName(out, name)
	return nbtName(out, value)
}

func nbtName(out []byte, value string) []byte {
	encoded := javaUTF(value)
	out = binary.BigEndian.AppendUint16(out, uint16(len(encoded)))
	return append(out, encoded...)
}

func javaUTF(value string) []byte {
	var out []byte
	for _, r := range value {
		switch {
		case r == 0:
			out = append(out, 0xc0, 0x80)
		case r > 0xffff:
			high, low := utf16.EncodeRune(r)
			for _, half := range []rune{high, low} {
				out = append(out, 0xe0|byte(half>>12), 0x80|byte(half>>6)&0x3f, 0x80|byte(half)&0x3f)
			}
		default:
			out = utf8.AppendRune(out, r)
		}
	}
	return out
}
