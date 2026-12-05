package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"regexp"

	"github.com/gigantino/waity/internal/whitelist"
)

var (
	errNoSuchPlayer = errors.New("no such Minecraft account")
	validName       = regexp.MustCompile(`^[A-Za-z0-9_]{3,16}$`)
)

func lookup(ctx context.Context, name string) (whitelist.Entry, error) {
	if !validName.MatchString(name) {
		return whitelist.Entry{}, errNoSuchPlayer
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, "https://api.mojang.com/users/profiles/minecraft/"+name, nil)
	if err != nil {
		return whitelist.Entry{}, err
	}
	res, err := http.DefaultClient.Do(req)
	if err != nil {
		return whitelist.Entry{}, err
	}
	defer res.Body.Close()

	switch res.StatusCode {
	case http.StatusOK:
	case http.StatusNotFound, http.StatusNoContent:
		return whitelist.Entry{}, errNoSuchPlayer
	default:
		return whitelist.Entry{}, fmt.Errorf("mojang answered %s", res.Status)
	}

	var profile struct {
		ID   string `json:"id"`
		Name string `json:"name"`
	}
	if err := json.NewDecoder(res.Body).Decode(&profile); err != nil {
		return whitelist.Entry{}, err
	}
	if len(profile.ID) != 32 {
		return whitelist.Entry{}, fmt.Errorf("mojang returned an odd id %q", profile.ID)
	}
	id := profile.ID
	return whitelist.Entry{
		UUID: id[0:8] + "-" + id[8:12] + "-" + id[12:16] + "-" + id[16:20] + "-" + id[20:32],
		Name: profile.Name,
	}, nil
}
