package tips

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

type console struct {
	at   string
	said []string
}

func (c *console) Run(command string) (string, error) {
	if strings.HasPrefix(command, "tellraw ") {
		c.said = append(c.said, command)
		return "", nil
	}
	if c.at == "" {
		return "", nil
	}
	return "Alex has the following entity data: [" + c.at + "]Steve has the following entity data: [0.5d, 64.0d, 0.5d]", nil
}

func TestTipsOnlyGoOutWhileSomeoneMoves(t *testing.T) {
	path := filepath.Join(t.TempDir(), "tips.txt")
	os.WriteFile(path, []byte("say \"hi\"\n\ndon't dig down\n"), 0o644)
	tipper := Tipper{Path: path}
	c := &console{}

	for step, want := range []struct {
		at   string
		tips int
	}{
		{"", 0},
		{"1.0d, 64.0d, 1.0d", 1},
		{"1.0d, 64.0d, 1.0d", 1},
		{"1.0d, 64.0d, 1.0d", 1},
		{"9.0d, 64.0d, 1.0d", 2},
		{"3.0d, 64.0d, 1.0d", 3},
		{"", 3},
	} {
		c.at = want.at
		if _, err := tipper.Tick(c); err != nil {
			t.Fatal(err)
		}
		if len(c.said) != want.tips {
			t.Fatalf("step %d: %d tips sent, want %d", step, len(c.said), want.tips)
		}
	}
	all := strings.Join(c.said, "\n")
	if !strings.Contains(all, `say \"hi\"`) || !strings.Contains(all, "don't dig down") {
		t.Fatalf("tips sent: %s", all)
	}
}
