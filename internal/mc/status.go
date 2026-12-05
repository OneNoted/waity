package mc

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"time"
)

const statusLimit = 1 << 22

func Online(addr string, timeout time.Duration) (int, error) {
	conn, err := net.DialTimeout("tcp", addr, timeout)
	if err != nil {
		return 0, err
	}
	defer conn.Close()
	conn.SetDeadline(time.Now().Add(timeout))

	if _, err := conn.Write(ProxyHeader(conn.LocalAddr(), conn.RemoteAddr())); err != nil {
		return 0, err
	}
	if err := WritePacket(conn, 0, AppendHandshake(nil, 0, "localhost", 25565, NextStatus)); err != nil {
		return 0, err
	}
	if err := WritePacket(conn, 0, nil); err != nil {
		return 0, err
	}
	id, body, err := ReadPacket(bufio.NewReader(conn), statusLimit)
	if err != nil {
		return 0, err
	}
	if id != 0 {
		return 0, errors.New("mc: unexpected status reply")
	}
	raw, err := ReadString(body, statusLimit)
	if err != nil {
		return 0, err
	}
	var status struct {
		Players struct {
			Online int `json:"online"`
		} `json:"players"`
	}
	if err := json.Unmarshal([]byte(raw), &status); err != nil {
		return 0, err
	}
	return status.Players.Online, nil
}

func ProxyHeader(source, destination net.Addr) []byte {
	src, _ := source.(*net.TCPAddr)
	dst, _ := destination.(*net.TCPAddr)
	if src == nil || dst == nil {
		return []byte("PROXY UNKNOWN\r\n")
	}
	if src4, dst4 := src.IP.To4(), dst.IP.To4(); src4 != nil && dst4 != nil {
		return fmt.Appendf(nil, "PROXY TCP4 %s %s %d %d\r\n", src4, dst4, src.Port, dst.Port)
	}
	return fmt.Appendf(nil, "PROXY TCP6 %s %s %d %d\r\n", sixteen(src.IP), sixteen(dst.IP), src.Port, dst.Port)
}

func sixteen(ip net.IP) string {
	if ip4 := ip.To4(); ip4 != nil {
		return "::ffff:" + ip4.String()
	}
	return ip.String()
}
