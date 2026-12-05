package main

import (
	"testing"

	"github.com/gigantino/waity/internal/players"
)

func TestStatusNamesBothTheServerAndTheLobby(t *testing.T) {
	for want, count := range map[string]players.Count{
		"3 playing, 1 in the lobby":      {Up: true, Server: 3, Lobby: 1},
		"3 playing":                      {Up: true, Server: 3},
		"Nobody playing, 2 in the lobby": {Up: true, Lobby: 2},
		"Nobody playing":                 {Up: true},
		"2 waiting in the lobby":         {Lobby: 2},
		"Asleep, join to wake it up":     {},
	} {
		if got := status(count); got != want {
			t.Errorf("%+v: got %q, want %q", count, got, want)
		}
	}
}
