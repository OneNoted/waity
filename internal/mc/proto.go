package mc

import (
	"bufio"
	"bytes"
	"errors"
	"io"
)

var (
	ErrVarInt  = errors.New("mc: varint too long")
	ErrTooLong = errors.New("mc: length out of range")
)

const (
	NextStatus   = 1
	NextLogin    = 2
	NextTransfer = 3
)

type Handshake struct {
	Protocol int32
	Next     int32
}

func ReadVarInt(r io.ByteReader) (int32, error) {
	var v uint32
	for shift := uint(0); shift < 35; shift += 7 {
		b, err := r.ReadByte()
		if err != nil {
			return 0, err
		}
		v |= uint32(b&0x7f) << shift
		if b&0x80 == 0 {
			return int32(v), nil
		}
	}
	return 0, ErrVarInt
}

func AppendVarInt(b []byte, v int32) []byte {
	u := uint32(v)
	for u >= 0x80 {
		b = append(b, byte(u)|0x80)
		u >>= 7
	}
	return append(b, byte(u))
}

func AppendString(b []byte, s string) []byte {
	return append(AppendVarInt(b, int32(len(s))), s...)
}

func ReadString(r *bytes.Reader, limit int) (string, error) {
	n, err := ReadVarInt(r)
	if err != nil {
		return "", err
	}
	if n < 0 || int(n) > limit || int(n) > r.Len() {
		return "", ErrTooLong
	}
	buf := make([]byte, n)
	if _, err := io.ReadFull(r, buf); err != nil {
		return "", err
	}
	return string(buf), nil
}

func ReadPacket(r *bufio.Reader, limit int) (int32, *bytes.Reader, error) {
	n, err := ReadVarInt(r)
	if err != nil {
		return 0, nil, err
	}
	if n <= 0 || int(n) > limit {
		return 0, nil, ErrTooLong
	}
	buf := make([]byte, n)
	if _, err := io.ReadFull(r, buf); err != nil {
		return 0, nil, err
	}
	body := bytes.NewReader(buf)
	id, err := ReadVarInt(body)
	if err != nil {
		return 0, nil, err
	}
	return id, body, nil
}

func Frame(id int32, body []byte) []byte {
	payload := append(AppendVarInt(nil, id), body...)
	return append(AppendVarInt(nil, int32(len(payload))), payload...)
}

func WritePacket(w io.Writer, id int32, body []byte) error {
	_, err := w.Write(Frame(id, body))
	return err
}

func ParseHandshake(body *bytes.Reader) (Handshake, error) {
	protocol, err := ReadVarInt(body)
	if err != nil {
		return Handshake{}, err
	}
	if _, err := ReadString(body, 1024); err != nil {
		return Handshake{}, err
	}
	var port [2]byte
	if _, err := io.ReadFull(body, port[:]); err != nil {
		return Handshake{}, err
	}
	next, err := ReadVarInt(body)
	if err != nil {
		return Handshake{}, err
	}
	return Handshake{Protocol: protocol, Next: next}, nil
}

func AppendHandshake(b []byte, protocol int32, host string, port uint16, next int32) []byte {
	b = AppendVarInt(b, protocol)
	b = AppendString(b, host)
	b = append(b, byte(port>>8), byte(port))
	return AppendVarInt(b, next)
}
