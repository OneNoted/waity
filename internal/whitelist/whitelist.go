package whitelist

import (
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"strings"

	"github.com/gigantino/waity/internal/files"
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
	return files.Replace(path, append(raw, '\n'))
}
