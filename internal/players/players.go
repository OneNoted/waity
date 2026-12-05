package players

import (
	"encoding/json"
	"os"

	"github.com/gigantino/waity/internal/files"
)

type Count struct {
	Up     bool `json:"up"`
	Server int  `json:"server"`
	Lobby  int  `json:"lobby"`
}

func Load(path string) (Count, error) {
	var count Count
	raw, err := os.ReadFile(path)
	if err != nil {
		return count, err
	}
	return count, json.Unmarshal(raw, &count)
}

func Save(path string, count Count) error {
	raw, err := json.Marshal(count)
	if err != nil {
		return err
	}
	return files.Replace(path, append(raw, '\n'))
}
