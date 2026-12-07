#!/usr/bin/env bash
# Reads a pull request body on stdin and prints the text of its "Deployment steps" section.
# Prints nothing (exit 0) when the PR needs no server command: the section is missing, empty,
# only HTML comments, or only the word None (any case, trimmed, an optional final period).
#
# The body is untrusted text. It is only ever read as data here: nothing in it is evaluated,
# expanded or passed to a shell.
#
# Rules for the section:
#   - A heading of any level (1 to 4) whose title is "Deployment steps" (any case) opens it.
#   - It ends at the next heading of the same or a higher level. A line inside a fenced code
#     block (``` or ~~~) is never a heading.
#   - HTML comments (<!-- ... -->, also over several lines) are removed first.
set -euo pipefail

steps=$(awk '
function trim(s) {
    sub(/^[ \t]+/, "", s)
    sub(/[ \t]+$/, "", s)
    return s
}
BEGIN { incomment = 0; infence = 0; insec = 0; done = 0; n = 0 }
{
    line = $0
    sub(/\r$/, "", line)

    # Remove HTML comments, which may start or end on any line.
    out = ""
    while (length(line) > 0) {
        if (incomment) {
            i = index(line, "-->")
            if (i == 0) { line = ""; break }
            line = substr(line, i + 3)
            incomment = 0
        } else {
            i = index(line, "<!--")
            if (i == 0) { out = out line; line = ""; break }
            out = out substr(line, 1, i - 1)
            line = substr(line, i + 4)
            incomment = 1
        }
    }
    line = out

    if (line ~ /^ ? ? ?(```|~~~)/) {
        infence = !infence
        if (insec) lines[++n] = line
        next
    }

    if (!infence && line ~ /^ ? ? ?#+([ \t]|$)/) {
        h = line
        sub(/^ +/, "", h)
        lvl = 0
        while (substr(h, lvl + 1, 1) == "#") lvl++
        title = substr(h, lvl + 1)
        sub(/[ \t]+#+[ \t]*$/, "", title)
        title = tolower(trim(title))
        if (insec && lvl <= seclvl) { insec = 0; done = 1 }
        if (!insec && !done && lvl <= 4 && title == "deployment steps") {
            insec = 1
            seclvl = lvl
            next
        }
    }

    if (insec) lines[++n] = line
}
END {
    first = 1
    last = n
    while (first <= last && trim(lines[first]) == "") first++
    while (last >= first && trim(lines[last]) == "") last--
    for (i = first; i <= last; i++) {
        text = lines[i]
        if (i == first) sub(/^[ \t]+/, "", text)
        if (i == last) sub(/[ \t]+$/, "", text)
        print text
    }
}
')

# "None" (any case, trimmed, optional final period) means no server command.
word=$(printf '%s' "$steps" | tr '[:upper:]' '[:lower:]' | tr -d '[:space:]')
word=${word%.}
if [ -z "$word" ] || [ "$word" = "none" ]; then
    exit 0
fi
printf '%s\n' "$steps"
