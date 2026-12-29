#include <cassert>
#include <iostream>
#include "Clipboard.h"

// Script a single shortcut and target without hooking a keyboard or mouse.
int protocol() {
    std::string command;
    if (!std::getline(std::cin, command) || command != "listen -1 6 32 1") return 3;
    std::cout << "ready\ndown 7\nup" << std::endl;
    if (!std::getline(std::cin, command) || command != "7 instant c3ludGhldGlj") return 4;
    std::cout << "miss" << std::endl;
    if (!std::getline(std::cin, command) || command.find("capture 1 ") != 0) return 5;
    std::cout << "shortcut 1 32 1" << std::endl;
    return 0;
}

int main(int argc, char** argv) {
    if (argc == 2 && std::string(argv[1]) == "--probe") {
        std::cout << "ready" << std::endl;
        return 0;
    }
    if (argc == 4) return protocol();
    int app, foreign;
    const Bytes rich{1,2,3,0,4}, plain{42,0,0,0}, other{20,0,0,0};
    const auto copy = [&](const Bytes& text) {
        assert(OpenClipboard(&foreign));
        assert(EmptyClipboard());
        assert(SetClipboardData(CF_UNICODETEXT, new Bytes(text)));
        assert(SetClipboardData(html, new Bytes(rich)));
        CloseClipboard();
    };
    copy(plain);
    auto previous = ClipboardData::capture(&app);
    auto text = ClipboardData::text(L"synthetic");
    ClipboardData::Publication publication;
    assert(previous && text);
    assert(text->publish(&app, previous->sequence, &publication));
    assert(publication.changed && publication.sequence == board.sequence);
    assert(*board.items.at(history) == Bytes(4,0));
    assert(*board.items.at(cloud) == Bytes(4,0));
    assert(previous->restore(&app, publication));
    assert(board.items.size() == 2);
    assert(*board.items.at(html) == rich && *board.items.at(CF_UNICODETEXT) == plain);

    // A clipboard watcher opens the freshly published text before us.
    board.busyOnPublish=2;
    previous=ClipboardData::capture(&app);
    publication={};
    assert(text->publish(&app,previous->sequence,&publication));
    assert(publication.sequence==board.sequence && previous->restore(&app,publication));
    assert(*board.items.at(html)==rich && *board.items.at(CF_UNICODETEXT)==plain);
    board.busyOnPublish=0;

    // A copy racing the publication or the deferred restore always wins.
    previous = ClipboardData::capture(&app);
    copy(other);
    publication = {};
    assert(!text->publish(&app, previous->sequence, &publication));
    assert(!publication.changed && *board.items.at(CF_UNICODETEXT) == other);
    previous = ClipboardData::capture(&app);
    assert(text->publish(&app, previous->sequence, &publication));
    copy(plain);
    assert(!previous->restore(&app, publication));
    assert(*board.items.at(CF_UNICODETEXT) == plain);
    publication.sequence = 0;
    assert(!previous->restore(&app, publication));

    // Partial publication still restores the original formats.
    previous = ClipboardData::capture(&app);
    board.refuse = history;
    publication = {};
    assert(!text->publish(&app, previous->sequence, &publication));
    assert(publication.changed);
    board.refuse = 0;
    assert(previous->restore(&app, publication));
    assert(*board.items.at(html) == rich && *board.items.at(CF_UNICODETEXT) == plain);

    assert(OpenClipboard(&foreign));
    assert(!ClipboardData::capture(&app));
    assert(SetClipboardData(CF_PRIVATEFIRST, new Bytes{0}));
    CloseClipboard();
    assert(!ClipboardData::capture(&app));
}
