package main

import (
	"errors"
	"path/filepath"
	"strings"
	"testing"
)

func TestAdminsAddListAndRemoveTips(t *testing.T) {
	book := &tipBook{path: filepath.Join(t.TempDir(), "tips.txt")}
	for number := 1; number <= 23; number++ {
		if _, _, err := book.add("tip  number " + strings.Repeat("x", number)); err != nil {
			t.Fatal(err)
		}
	}
	if _, _, err := book.add("TIP number x"); !errors.Is(err, errDuplicateTip) {
		t.Fatalf("duplicate was accepted: %v", err)
	}

	last, err := book.page(99)
	if err != nil || last.page != 3 || last.pages != 3 || last.total != 23 || len(last.lines) != 3 {
		t.Fatalf("last page: %+v, %v", last, err)
	}
	if !strings.HasPrefix(last.lines[0], "`21.` tip number x") {
		t.Fatalf("first line of the last page: %s", last.lines[0])
	}

	removed, err := book.remove(2)
	if err != nil || removed != "tip number xx" {
		t.Fatalf("removed %q, %v", removed, err)
	}
	if _, err := book.remove(23); !errors.Is(err, errNoSuchTip) {
		t.Fatalf("removing a missing tip: %v", err)
	}
	first, _ := book.page(1)
	if first.total != 22 || !strings.HasSuffix(first.lines[1], "tip number xxx") {
		t.Fatalf("after removal: %+v", first)
	}
}
