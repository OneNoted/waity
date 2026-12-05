package main

import (
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/gigantino/waity/internal/rcon"
)

func main() {
	dir := flag.String("dir", ".", "Paper server directory holding server.properties")
	flag.Parse()
	if flag.NArg() == 0 {
		fmt.Fprintln(os.Stderr, "usage: waity-rcon [-dir server] <command...>")
		os.Exit(2)
	}
	target, err := rcon.FromProperties(filepath.Join(*dir, "server.properties"))
	if err != nil {
		fail(err)
	}
	out, err := target.Exec(strings.Join(flag.Args(), " "), 10*time.Second)
	if err != nil {
		fail(err)
	}
	fmt.Println(out)
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}
