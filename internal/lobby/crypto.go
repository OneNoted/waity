package lobby

import (
	"crypto/cipher"
	"crypto/sha1"
	"math/big"
)

type cfb8 struct {
	block   cipher.Block
	iv      [16]byte
	decrypt bool
}

func newCFB8(block cipher.Block, iv []byte, decrypt bool) *cfb8 {
	stream := &cfb8{block: block, decrypt: decrypt}
	copy(stream.iv[:], iv)
	return stream
}

func (c *cfb8) XORKeyStream(dst, src []byte) {
	var pad [16]byte
	for i, in := range src {
		c.block.Encrypt(pad[:], c.iv[:])
		out := in ^ pad[0]
		copy(c.iv[:], c.iv[1:])
		if c.decrypt {
			c.iv[15] = in
		} else {
			c.iv[15] = out
		}
		dst[i] = out
	}
}

func serverHash(parts ...[]byte) string {
	sum := sha1.New()
	for _, part := range parts {
		sum.Write(part)
	}
	digest := sum.Sum(nil)
	negative := digest[0]&0x80 != 0
	if negative {
		carry := true
		for i := len(digest) - 1; i >= 0; i-- {
			digest[i] = ^digest[i]
			if carry {
				digest[i]++
				carry = digest[i] == 0
			}
		}
	}
	text := new(big.Int).SetBytes(digest).Text(16)
	if negative {
		return "-" + text
	}
	return text
}
