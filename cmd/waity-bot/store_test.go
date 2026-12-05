package main

import (
	"errors"
	"path/filepath"
	"testing"

	"github.com/gigantino/waity/internal/whitelist"
)

func TestEachDiscordUserHoldsOneAccount(t *testing.T) {
	dir := t.TempDir()
	s := &store{linksPath: filepath.Join(dir, "links.json"), whitelistPath: filepath.Join(dir, "whitelist.json")}
	whitelist.Save(s.whitelistPath, []whitelist.Entry{{UUID: "admin", Name: "AddedByHand"}})

	alex := whitelist.Entry{UUID: "a", Name: "Alex"}
	steve := whitelist.Entry{UUID: "s", Name: "Steve"}

	if _, err := s.claim("discord-1", alex); err != nil {
		t.Fatal(err)
	}
	if _, err := s.claim("discord-2", alex); !errors.Is(err, errTaken) {
		t.Fatalf("second claim of the same account: %v", err)
	}
	result, err := s.claim("discord-1", steve)
	if err != nil || result.replaced == nil || result.replaced.Name != "Alex" {
		t.Fatalf("switching accounts: %+v, %v", result, err)
	}

	entries, _ := whitelist.Load(s.whitelistPath)
	if len(entries) != 2 || !whitelist.HasName(entries, "Steve") || !whitelist.HasName(entries, "AddedByHand") || whitelist.HasName(entries, "Alex") {
		t.Fatalf("whitelist after switch: %+v", entries)
	}
	if _, err := s.claim("discord-2", alex); err != nil {
		t.Fatalf("freed account should be claimable: %v", err)
	}
}
