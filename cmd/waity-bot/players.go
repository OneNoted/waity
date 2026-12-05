package main

import (
	"context"
	"fmt"
	"time"

	"github.com/bwmarrin/discordgo"

	"github.com/gigantino/waity/internal/players"
)

func status(count players.Count) string {
	switch {
	case count.Up && count.Server == 0 && count.Lobby == 0:
		return "Nobody playing"
	case count.Up && count.Lobby == 0:
		return fmt.Sprintf("%d playing", count.Server)
	case count.Up && count.Server == 0:
		return fmt.Sprintf("Nobody playing, %d in the lobby", count.Lobby)
	case count.Up:
		return fmt.Sprintf("%d playing, %d in the lobby", count.Server, count.Lobby)
	case count.Lobby == 0:
		return "Asleep, join to wake it up"
	default:
		return fmt.Sprintf("%d waiting in the lobby", count.Lobby)
	}
}

func showPlayers(ctx context.Context, session *discordgo.Session, path string) {
	ticker := time.NewTicker(15 * time.Second)
	defer ticker.Stop()
	for {
		text := ""
		if count, err := players.Load(path); err == nil {
			text = status(count)
		}
		session.UpdateCustomStatus(text)
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
}
