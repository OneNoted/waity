package main

import (
	"errors"
	"fmt"
	"log"
	"strconv"
	"strings"
	"sync"

	"github.com/bwmarrin/discordgo"

	"github.com/gigantino/waity/internal/tips"
)

const (
	tipsPerPage  = 10
	tipMaxLength = 200
	pagePrefix   = "protip:"
)

var (
	errDuplicateTip = errors.New("tip already exists")
	errNoSuchTip    = errors.New("no tip with that number")
)

type tipBook struct {
	mu   sync.Mutex
	path string
}

type tipPage struct {
	lines              []string
	page, pages, total int
}

func (t *tipBook) add(text string) (int, string, error) {
	t.mu.Lock()
	defer t.mu.Unlock()
	text = strings.Join(strings.Fields(text), " ")
	all, err := tips.Load(t.path)
	if err != nil {
		return 0, "", err
	}
	for _, existing := range all {
		if strings.EqualFold(existing, text) {
			return 0, "", errDuplicateTip
		}
	}
	all = append(all, text)
	return len(all), text, tips.Save(t.path, all)
}

func (t *tipBook) remove(number int) (string, error) {
	t.mu.Lock()
	defer t.mu.Unlock()
	all, err := tips.Load(t.path)
	if err != nil {
		return "", err
	}
	if number < 1 || number > len(all) {
		return "", errNoSuchTip
	}
	removed := all[number-1]
	return removed, tips.Save(t.path, append(all[:number-1], all[number:]...))
}

func (t *tipBook) page(page int) (tipPage, error) {
	t.mu.Lock()
	defer t.mu.Unlock()
	all, err := tips.Load(t.path)
	if err != nil {
		return tipPage{}, err
	}
	view := tipPage{total: len(all), pages: max(1, (len(all)+tipsPerPage-1)/tipsPerPage)}
	view.page = min(max(page, 1), view.pages)
	first := (view.page - 1) * tipsPerPage
	for index := first; index < min(first+tipsPerPage, len(all)); index++ {
		view.lines = append(view.lines, fmt.Sprintf("`%d.` %s", index+1, all[index]))
	}
	return view, nil
}

func tipCommand(contexts *[]discordgo.InteractionContextType) *discordgo.ApplicationCommand {
	admin := int64(discordgo.PermissionAdministrator)
	one := 1.0
	return &discordgo.ApplicationCommand{
		Name:                     "protip",
		Description:              "Manage the pro tips shown in the Minecraft chat",
		Contexts:                 contexts,
		DefaultMemberPermissions: &admin,
		Options: []*discordgo.ApplicationCommandOption{{
			Type:        discordgo.ApplicationCommandOptionSubCommand,
			Name:        "add",
			Description: "Add a pro tip",
			Options: []*discordgo.ApplicationCommandOption{{
				Type:        discordgo.ApplicationCommandOptionString,
				Name:        "text",
				Description: "The tip, without the \"pro tip:\" in front",
				Required:    true,
				MaxLength:   tipMaxLength,
			}},
		}, {
			Type:        discordgo.ApplicationCommandOptionSubCommand,
			Name:        "list",
			Description: "List the pro tips",
			Options: []*discordgo.ApplicationCommandOption{{
				Type:        discordgo.ApplicationCommandOptionInteger,
				Name:        "page",
				Description: "Page to open",
				MinValue:    &one,
			}},
		}, {
			Type:        discordgo.ApplicationCommandOptionSubCommand,
			Name:        "remove",
			Description: "Remove a pro tip",
			Options: []*discordgo.ApplicationCommandOption{{
				Type:        discordgo.ApplicationCommandOptionInteger,
				Name:        "number",
				Description: "The tip's number in /protip list",
				Required:    true,
				MinValue:    &one,
			}},
		}},
	}
}

func isAdmin(i *discordgo.InteractionCreate) bool {
	return i.Member != nil && i.Member.Permissions&discordgo.PermissionAdministrator != 0
}

func (b *bot) tipCommand(s *discordgo.Session, i *discordgo.InteractionCreate) {
	options := i.ApplicationCommandData().Options
	if len(options) == 0 {
		return
	}
	data := &discordgo.InteractionResponseData{Content: "Only server admins can manage the pro tips."}
	if isAdmin(i) {
		data = b.tipReply(i.Member.User.ID, options[0])
	}
	data.Flags = discordgo.MessageFlagsEphemeral
	respond(s, i, discordgo.InteractionResponseChannelMessageWithSource, data)
}

func (b *bot) tipReply(admin string, sub *discordgo.ApplicationCommandInteractionDataOption) *discordgo.InteractionResponseData {
	failed := &discordgo.InteractionResponseData{Content: "Something went wrong while saving the pro tips."}
	switch sub.Name {
	case "add":
		number, text, err := b.tips.add(sub.Options[0].StringValue())
		if errors.Is(err, errDuplicateTip) {
			return &discordgo.InteractionResponseData{Content: "That pro tip is already in the list."}
		}
		if err != nil || text == "" {
			log.Printf("bot: adding a tip failed: %v", err)
			return failed
		}
		log.Printf("bot: %s added tip %d: %s", admin, number, text)
		return &discordgo.InteractionResponseData{Content: fmt.Sprintf("Added pro tip %d: %s", number, text)}
	case "remove":
		number := int(sub.Options[0].IntValue())
		text, err := b.tips.remove(number)
		if errors.Is(err, errNoSuchTip) {
			return &discordgo.InteractionResponseData{Content: fmt.Sprintf("There is no pro tip %d. Check the numbers with `/protip list`.", number)}
		}
		if err != nil {
			log.Printf("bot: removing tip %d failed: %v", number, err)
			return failed
		}
		log.Printf("bot: %s removed tip %d: %s", admin, number, text)
		return &discordgo.InteractionResponseData{Content: fmt.Sprintf("Removed pro tip %d: %s", number, text)}
	default:
		page := 1
		if len(sub.Options) > 0 {
			page = int(sub.Options[0].IntValue())
		}
		return b.tipList(page)
	}
}

func (b *bot) tipList(page int) *discordgo.InteractionResponseData {
	view, err := b.tips.page(page)
	if err != nil {
		log.Printf("bot: reading the tips failed: %v", err)
		return &discordgo.InteractionResponseData{Content: "The pro tips cannot be read right now."}
	}
	description := "There are no pro tips yet. Add one with `/protip add`."
	if view.total > 0 {
		description = strings.Join(view.lines, "\n")
	}
	return &discordgo.InteractionResponseData{
		Embeds: []*discordgo.MessageEmbed{{
			Title:       "Pro tips",
			Description: description,
			Footer:      &discordgo.MessageEmbedFooter{Text: fmt.Sprintf("Page %d of %d, %d tips in total", view.page, view.pages, view.total)},
		}},
		Components: []discordgo.MessageComponent{discordgo.ActionsRow{Components: []discordgo.MessageComponent{
			discordgo.Button{Label: "Previous", Style: discordgo.SecondaryButton, CustomID: pagePrefix + strconv.Itoa(view.page-1), Disabled: view.page <= 1},
			discordgo.Button{Label: "Next", Style: discordgo.SecondaryButton, CustomID: pagePrefix + strconv.Itoa(view.page+1), Disabled: view.page >= view.pages},
		}}},
	}
}

func (b *bot) tipButton(s *discordgo.Session, i *discordgo.InteractionCreate) {
	target, found := strings.CutPrefix(i.MessageComponentData().CustomID, pagePrefix)
	page, err := strconv.Atoi(target)
	if !found || err != nil || !isAdmin(i) {
		return
	}
	respond(s, i, discordgo.InteractionResponseUpdateMessage, b.tipList(page))
}

func respond(s *discordgo.Session, i *discordgo.InteractionCreate, kind discordgo.InteractionResponseType, data *discordgo.InteractionResponseData) {
	if err := s.InteractionRespond(i.Interaction, &discordgo.InteractionResponse{Type: kind, Data: data}); err != nil {
		log.Printf("bot: cannot reply: %v", err)
	}
}
