package lobby

import (
	"bufio"
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/rsa"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"time"

	"github.com/gigantino/waity/internal/mc"
)

type Property struct {
	Name      string `json:"name"`
	Value     string `json:"value"`
	Signature string `json:"signature"`
}

type Profile struct {
	ID         [16]byte
	Name       string
	Properties []Property
}

func (l *Lobby) login(conn net.Conn, r *bufio.Reader, name string) (*player, *bufio.Reader, error) {
	challenge := make([]byte, 4)
	rand.Read(challenge)
	hello := mc.AppendString(nil, "")
	hello = append(mc.AppendVarInt(hello, int32(len(l.public))), l.public...)
	hello = append(mc.AppendVarInt(hello, int32(len(challenge))), challenge...)
	if _, err := conn.Write(mc.Frame(loginHello, append(hello, 1))); err != nil {
		return nil, nil, err
	}

	id, body, err := mc.ReadPacket(r, 4096)
	if err != nil {
		return nil, nil, err
	}
	if id != loginKey {
		return nil, nil, fmt.Errorf("expected the encryption reply, got packet %d", id)
	}
	secret, err := l.decrypt(body)
	if err != nil {
		return nil, nil, err
	}
	echoed, err := l.decrypt(body)
	if err != nil {
		return nil, nil, err
	}
	if !bytes.Equal(echoed, challenge) || len(secret) != 16 {
		return nil, nil, errors.New("encryption handshake does not match")
	}

	block, err := aes.NewCipher(secret)
	if err != nil {
		return nil, nil, err
	}
	encrypted := cipher.StreamWriter{S: newCFB8(block, secret, false), W: conn}
	r = bufio.NewReader(cipher.StreamReader{S: newCFB8(block, secret, true), R: r})

	profile, err := l.auth(name, serverHash(secret, l.public))
	if err != nil {
		mc.Kick(encrypted, mc.Text{Text: "Could not verify your Minecraft account. Restart the game and try again."})
		return nil, nil, err
	}
	if !l.opts.Home.Allowed(profile.Name) {
		mc.Kick(encrypted, l.opts.Denied)
		return nil, nil, errors.New("not whitelisted")
	}

	var session [16]byte
	rand.Read(session[:])
	if _, err := encrypted.Write(loginFinishedPacket(profile, session)); err != nil {
		return nil, nil, err
	}
	id, _, err = mc.ReadPacket(r, 64)
	if err != nil {
		return nil, nil, err
	}
	if id != loginAcknowledged {
		return nil, nil, fmt.Errorf("expected the login acknowledgement, got packet %d", id)
	}
	return &player{profile: profile, conn: conn, out: make(chan []byte, 512), encrypted: encrypted}, r, nil
}

func (l *Lobby) decrypt(body *bytes.Reader) ([]byte, error) {
	size, err := mc.ReadVarInt(body)
	if err != nil {
		return nil, err
	}
	if size < 0 || int(size) > body.Len() {
		return nil, mc.ErrTooLong
	}
	sealed := make([]byte, size)
	io.ReadFull(body, sealed)
	return rsa.DecryptPKCS1v15(nil, l.key, sealed)
}

func (l *Lobby) configure(p *player, r *bufio.Reader) error {
	if _, err := p.encrypted.Write(l.config); err != nil {
		return err
	}
	for {
		id, _, err := mc.ReadPacket(r, packetLimit)
		if err != nil {
			return err
		}
		if id == configFinish {
			return nil
		}
	}
}

func mojang(name, hash string) (Profile, error) {
	client := http.Client{Timeout: 10 * time.Second}
	res, err := client.Get("https://sessionserver.mojang.com/session/minecraft/hasJoined?username=" + url.QueryEscape(name) + "&serverId=" + url.QueryEscape(hash))
	if err != nil {
		return Profile{}, err
	}
	defer res.Body.Close()
	if res.StatusCode != http.StatusOK {
		return Profile{}, fmt.Errorf("session server answered %s", res.Status)
	}
	var reply struct {
		ID         string     `json:"id"`
		Name       string     `json:"name"`
		Properties []Property `json:"properties"`
	}
	if err := json.NewDecoder(res.Body).Decode(&reply); err != nil {
		return Profile{}, err
	}
	raw, err := hex.DecodeString(reply.ID)
	if err != nil || len(raw) != 16 {
		return Profile{}, fmt.Errorf("session server returned an odd id %q", reply.ID)
	}
	profile := Profile{Name: reply.Name, Properties: reply.Properties}
	copy(profile.ID[:], raw)
	return profile, nil
}
