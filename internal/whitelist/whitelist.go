package whitelist

import (
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
)

type Entry struct {
	UUID string `json:"uuid"`
	Name string `json:"name"`
}

func Load(path string) ([]Entry, error) {
	entries := []Entry{}
	if err := ReadJSON(path, &entries); err != nil {
		return nil, err
	}
	return entries, nil
}

func Save(path string, entries []Entry) error {
	return WriteJSON(path, entries)
}

func HasName(entries []Entry, name string) bool {
	for _, e := range entries {
		if strings.EqualFold(e.Name, name) {
			return true
		}
	}
	return false
}

func Without(entries []Entry, uuid string) []Entry {
	kept := []Entry{}
	for _, e := range entries {
		if e.UUID != uuid {
			kept = append(kept, e)
		}
	}
	return kept
}

func With(entries []Entry, entry Entry) []Entry {
	return append(Without(entries, entry.UUID), entry)
}

func ReadJSON(path string, v any) error {
	raw, err := os.ReadFile(path)
	if errors.Is(err, fs.ErrNotExist) || (err == nil && len(strings.TrimSpace(string(raw))) == 0) {
		return nil
	}
	if err != nil {
		return err
	}
	return json.Unmarshal(raw, v)
}

func WriteJSON(path string, v any) error {
	raw, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return err
	}
	tmp, err := os.CreateTemp(filepath.Dir(path), ".tmp-*")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	if _, err := tmp.Write(append(raw, '\n')); err != nil {
		tmp.Close()
		return err
	}
	if err := tmp.Chmod(0o644); err != nil {
		tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	return os.Rename(tmp.Name(), path)
}
