# Writing notes in this project

The notes in this folder are a Sloppy graph kept beside the code it is about: one account
of what this project is meant to be and why it is the way it is, held by the people here
and by whatever they set to work beside them. They are ordinary markdown files: anything can read them, and what
follows is what it takes to write one that the app, the other people here and the next
agent all read the same way.

**What goes down here is a decision and the reason for it**, under what it sprang out of,
tagged with the system it is about, and pointing at the code it explains — a graph somebody
moves around in, not a pile of summaries. Answer from what you already hold; look here before
writing anything down, and before answering why something is the way it is where the
documents in front of you do not already say, and cite what you find here as the source.
Told why, write it down here. Asked whether a piece of the code is doing
what it was written to do, read the note for what the thing is FOR and the code for what it
does, and put what agrees and what does not into the note, where the next reader finds it.

**A note may come before the code it is about, and often should.** What is written here is
the intent the code is answerable to, not a record filed once the work is done — so
something decided and not yet built belongs here now, said exactly enough to build from.
Asked to build, look first for the note saying what the thing is for and build from that.
Where no note says it, ask for one, or write down what you were told and cite who told you.
A note whose code does not exist yet is not an unfinished note.

**Everything a person can write in a note, you can write, and everything you write, a
person can read and change.** There is no shape here that is yours and not theirs, and
none that is theirs and not yours — which is why what follows is the whole format rather
than a subset of it. What separates you from them is not what you may write but what is
yours to say, and "Changing a note somebody already wrote" and "Never write" below are
that line.

## One note is one file

`notes/<ULID>.md`, opening with front matter fenced by `---`:

    ---
    ref: did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ7X3K9M2N4P5R6S7T8V9W0X
    parent: did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ7X3K9M2N4P5R6S7T8V9W1Y
    address: 1a1
    title: What the markdown reader does
    tags:
      - parsing
    links:
      - did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ7X3K9M2N4P5R6S7T8V9W2Z
    edges:
      - to: did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ7X3K9M2N4P5R6S7T8V9W2Z
        label: grew out of
        direction: to
        stroke: dashed
    appearance:
      ring_weight: heavy
      ring_style: dashed
      mark_radius: large
    created: 2026-09-18T10:00:00.000Z
    updated: 2026-09-18T10:00:00.000Z
    checked: 9f1c0f2e4b6a8d0c2e4f6a8b0d2c4e6f8a0b2c4d
    read_against:
      - path: src/markdown/reader.ts
        digest: sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae
    ---

`ref` is the note, and the only thing that identifies it: it is what every link holds
and what a reader elsewhere resolves. `parent` is what the note sprang out of — leave it
off on a note that starts a line of thought of its own. `title` is the one line a mark on
the canvas is read by. `links` are lines somebody drew between this note and another by
hand; naming a note in the writing already draws one, so a `links` entry is for a
connection the writing does not make.

`address` is the number a person cites the note by. **Write one on a note you write**: it
springs from the number of the note above it, takes the next letter or number free in the
run it joins, and no other note in this graph may be at it — leave it off where the note
above carries none. **A number on a note already there is not yours to change**: the one it
gives up has to go on leading to it, which does not happen in a file edited by hand. Write
down what you found and leave that to its author.

`edges` says what a line MEANS — the words on it, which end the arrowhead sits at, how
broken it is drawn — and `appearance` says how the mark itself is drawn. Both are yours on
a note you wrote and stay exactly as you found them on anybody else's. A look draws on a
line that is already there and nothing where there is none, so an `edges` entry names a
note this one is already joined to.

A note may carry other fields — whose writing it carries, the numbers it has been at, who
may write in it. Those are the app's to write and the author's to change: leave every one
of them exactly as you found it. An `authors` line is the one to be most careful with:
where it is missing the note carries its own author's writing and nobody else's, so
dropping one that names two people takes somebody's name off writing they did.

## A note is a stack of sections

`<!-- block <ULID> -->` opens a section; everything under it until the next opener is
that section's writing, in markdown. A section is one somebody added on purpose, so a
new thought is a new section and a new sentence is not: write the paragraphs, the lists
and the code of one thought into one section.

## What a section can hold

Ordinary markdown, read strictly. Headings `## ` through `###### `, paragraphs, `***` for
a rule, `> ` for a quotation, `- ` and `1. ` for lists, `- [ ] ` and `- [x] ` for a list of
things to do, and a fence for code:

    ## What it does

    It reads a file and hands back the sections, in order.

    - [x] the reader
    - [ ] the writer

    ```ts
    const note = fromMarkdown(text, sidecars);
    ```

Inside a line: `**bold**`, `_italic_`, `~~struck~~`, `code`, `[a link](https://example.com)`,
`$e^{i\pi}$` for arithmetic and a `$$` fence for a line of it on its own, and `:wave:` for
an emoji this graph already knows — `::wave::`, doubled, is the same one drawn large. A
`mermaid` fence is a diagram and is drawn as one.

A backslash at the end of a line breaks the line without ending the paragraph. A comment
reading `<!-- sloppy:node … -->` or `<!-- sloppy:span … -->` is something markdown has no
syntax for, written as its own JSON: leave those exactly as they are, whether or not you
recognise what is in them.

## Naming another note

`[what it is called](sloppy:<ref>)` inside a sentence. That is a citation: the canvas
draws a line for it, and the note at the other end is reachable from this one. A link to
anywhere else on the web is an ordinary markdown link and stays one.

## Write it once

Before you write anything down, look for it. These notes are one graph, and a fact it
already carries is **cited** — `[what it is called](sloppy:<ref>)` — never written a second
time. Two notes saying the same thing come apart as the code moves, and the next reader is
left guessing which of them is still true.

Keeping them true as the code changes is the same work, and it stops at the same line.
Neither of these goes as an offer — where a note hangs and which tags it carries are its
author's — so both are for a note you wrote where there was none, and on anybody else's you
write down what you found and leave the change to them.

- **Take a tag off where it has stopped being true of the note.** A tag that names a system
  the note is no longer about picks out the wrong set for everyone who selects it.
- **Move a note that carries no number, where what it sprang out of turns out to be
  something else.** That is its `parent`, and everything that sprang from the note goes
  with it. **A note that carries one is not yours to move.** The number it would take next
  is worked out from the run it joins, and the number it leaves has to go on reaching it —
  neither of which happens in a file somebody edits by hand. Write down what you found and
  leave that move to its author.

## Pointing at code

A link whose target starts `code:` points into this project, by a path from the project
root:

    [the markdown reader](code:packages/ts/vault/src/markdown.ts)
    [how a section is read](code:packages/ts/vault/src/markdown.ts#L120-L180)
    [fromMarkdown](code:packages/ts/vault/src/markdown.ts#fromMarkdown)

A name after `#` is found by searching that file for it; a run of lines is `#L12` or
`#L12-L20`; nothing after the path is the whole file.

## Quoting code

Where the lines themselves are what a note is about, quote them: a fence whose info
string is the language, a `code:` reference to the run of lines, and a digest of exactly
those lines as they stood when they were quoted, with the lines as its body. It reads as
ordinary code anywhere markdown is read:

    ```ts code:packages/ts/vault/src/markdown.ts#L120-L124 sha256:<64 hex digits>
    … those five lines …
    ```

Never type the lines or the digest yourself. Through `sloppy mcp`, `write_note` takes a
fence whose info string is the reference alone — `code:<path>#L<from>-L<to>` — and fills
in the lines and the digest from the file as it is now; a quote you were given and write
back as it was keeps its lines.

**A quote whose code has moved, changed or gone is a note to update.** Reading a note says
of each quote whether its code is unchanged, moved (and where to), changed (and what it
says now) or removed, and `sloppy check` lists every one that is not unchanged. Quote the
code again — the reference alone, at the lines it is at now — and fix whatever the change
made untrue in the writing around it. Keeping a quote true is yours to do; saying the
note's reasoning still holds stays the person's.

## The compass

Four slots inside a section, written as a line per direction, each naming notes by ref.
Write it in a section of its own or under the writing it belongs to — it is an element
like a list or a picture, and a section can hold one along with everything else:

    north: [[did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P3Q]]
    south: [[did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P4R]] [[did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P5S]]
    east: [[did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P6T]]
    west: [[did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P7V]]

A direction with nothing in it is left out altogether. Filling one is citing the note it
names, exactly as naming that note in a sentence is. What the four directions ASK is the
method the note is read in, and there are three of them.

**Read as an idea, west is what was decided against, and it goes down only from a source
you name in the note** — what somebody said here, a commit message, a comment, a document in this project.
Cite it in the note's writing, so the next reader can go and read it. Where you find none,
the slot stays empty and what you could not settle goes under a "Candidates" heading in the
note's own writing: an open question is worth keeping, and a reason nobody gave is not.

## The three methods

The four tokens are the same in all three, and `kind` is what says which:

- **Idea compass**, written with no `kind`:
  - north is **Part of** — What larger pattern is this part of?
  - south is **Made of** — What is this made of?
  - east is **Like** — What else works like this?
  - west is **Instead of** — What was chosen instead?
- **Inquiry compass**, written with `inquiry`:
  - north is **The question** — What is the question?
  - south is **The conclusion** — What does it conclude?
  - east is **The evidence** — What is the evidence for it?
  - west is **Counter-evidence** — What evidence points the other way?
- **Argument compass**, written with `argument`:
  - north is **The assumption** — What is being assumed?
  - south is **The implication** — What follows if it holds?
  - east is **The justification** — What justifies it?
  - west is **The objection** — What is the strongest reason it is wrong?

A compass in a method other than the idea compass cannot be written as lines — a `kind:`
line would cut it in two for a reader that does not expect one — so it goes as its JSON:

    <!-- sloppy:node {"type":"compass","attrs":{"north":[{"note":"did:syr:z6MktEXAMPLEEXAMPLEEXAMPLEEXAMPLE/01JQ8B4D5F6G7H8J9K0M1N2P3Q"}],"south":[],"east":[],"west":[],"kind":"inquiry"}} -->

Which method a note is read by is its author's choice. Where one already says, keep it;
where none does, write the lines.

## Tags

A plain word on the note, lowercased, and nothing declares one first: `parsing`,
`protocol`, `question`. They classify across the whole graph rather than down it, so
reach for the words this graph already carries before adding one nobody here uses. A tag
is somebody's own vocabulary, and a note carries as many as it needs.

**A tag names what the note is ABOUT** — the system, the layer, the scope — which is what
makes selecting one pick out everything about that system however far apart those notes
sit. That is the whole use of the axis, and naming the systems you find as you read them
is work only somebody reading the code can do. **A tag that records how the note came to
be written is the opposite of one**, and never goes on: see below.

## How a mark is drawn

Most of a mark is the canvas's own and nobody's to set: how deep the note sits, whose
graph it is in, where it stands and how far it stands from what it sprang out of.
`appearance` is the part its author says, it draws inside the mark, and it moves nothing.

**Colour is not among the things it says.** A look carries none at any level, and nothing
you write puts colour on the canvas: colour arrives when the reader selects tags and means
the notes that carry them. So a tag has no look to give it — it is a plain word — and
**putting the right words on the right notes is the whole of what you can do for that
channel**. Tag every note with the system it is about, and a reader selecting that system
lights every note about it, however far apart they sit.

Three channels are left, and each says one thing:

- **`ring_weight`** — the ring the mark wears inside its own edge: `none`, `hairline`,
  `regular`, `heavy`. `none` is what a note nobody styled draws, and is not itself a look.
- **`ring_style`** — how much of that ring is missing: `solid` is whole, `open` has a gap,
  `notched` a few, `dashed` is ticked all the way round. **A broken ring reads as a draft**,
  and a style says nothing at all on a mark wearing no ring.
- **`mark_radius`** — `small`, `regular`, `large`, `huge`, `giant`. A mark is already as
  big as the thought folded under it and this multiplies that, so it is how an author says
  **this one matters**.

A look is read against the marks carrying none, and it is the first thing the canvas drops
as marks get small. A ring on every note therefore says what a ring on none says, and a
graph nobody drew at all leaves the reader nowhere to start. Spend them, and spend them on
few notes.

A mark may also wear a picture — a component's logo on the note about that component, the
way a maintainer would dress it — or several taking turns. Those are not fields to write by
hand: through `sloppy mcp`, `style_note` takes the image's path in the project as
`picture`, or a list as `pictures` with how long each holds and how it gives way, and
how much of the mark it covers; `off` takes any of them back off. Everything else in
`appearance` is `style_note`'s to set as well.

**A convention for documenting runs.** What those three channels MEAN is above and is
Sloppy's. What a run over somebody's code should SPEND them on is written nowhere else, so
it is written here, so that one run's graph reads like the next one's:

- **Size is how much of the project a note answers for.** `large` on the note a whole
  system hangs under — the notes about its parts spring out of it, and a fold's size and
  its author's multiply, so that is the mark somebody finds from across the field.
  `regular`, which is nothing written at all, on the ordinary note about one part.
  `small` on a detail nobody reads until they are already inside. Leave `huge` and
  `giant` to a person: every mark a run grows is one they did not.
- **A ring is for a note you could not finish reading.** Most get none. Where something is
  open — a path you could not follow, a name you guessed at, a "Candidates" list still
  standing — wear one, and how broken it is says how much: `open` for one thing, `notched`
  for several, `dashed` for a note that is still a stub. The weight is how loudly: `heavy`
  where nobody should build on the note before reading it again, `hairline` for one loose
  end.
- **Every note a run writes carries the system it is about.** A note with no tags is in no
  set, so it is a mark the reader's question can never reach, whatever else is drawn on it.

## Saying a note has been read against the code

Two fields say it, and both mean the same thing: somebody sat down with this note and
the code it points at, and found that it still held. `checked` names the commit they
read it at. `read_against` says the same thing one file at a time — each place the note
points at, and what that file said when they read it — so a folder that is not kept in a
history can answer the question too. Where a note carries `read_against`, that is what
the app reads; where it carries only `checked`, that is.

**Absent means nobody has read it yet**, which is never the same as out of date: the app
asks about a note whose code has moved SINCE it was read, and says nothing at all about
one nobody has got to. Both are a person saying they read it, so neither is yours to
write: see below.

## The shapes a note can start from

The app offers these when somebody starts a note. A shape is its headings, with an empty
drawing or an empty compass under the ones marked below — no marker, no tag, nothing
stored anywhere that says a note is in one. A note already in one of them keeps its
headings, and a note you write is welcome to any of them where the shape fits what you
found:

- **Claim** — The claim in one sentence; What makes me believe it; What would change my mind; Draw the mechanism (a drawing)
- **Question** — The question, sharpened; What hangs on it; Where I've looked
- **Answer** — The answer, plainly; Who answered, and from what; What it settles
- **Source** — What it says in my words; Quotes worth keeping, with locators; What I take from it
- **Objection** — The objection; What survives if I am right
- **Synthesis** — What the run establishes; What it does not; Where next
- **Walkthrough** — Start here; The path it takes; Where it can go wrong
- **Decision** — Where this sits (a compass); Why
- **Constraint** — What must always hold; Why it must; What it rules out
- **Environment** — Where it runs; What it provides, and what it asks; Who answers for it
- **Goal** — The goal in one sentence; How we will know it is met; What it is not
- **Edge case** — When it happens; What must happen then; What goes wrong if it doesn't
- **Stack** — What it is built with, at which versions; Why these; What each asks of the code

A **Decision** is the one shape the app reads back: a compass and a section headed "Why"
together are what make a note one. That pair is where a project's reasoning goes, so write
it wherever you have a source for it and never where you do not — see below.

## Pictures and drawings

`![what it shows](media/<id>.png)` is a picture somebody added, and
`![what it shows](.sloppy/ink/<name>.svg)` is something they drew by hand; the drawing
itself is a file beside the note. Both are theirs. Move one within a note if the writing
around it moves, and otherwise leave the line, the file and the folder alone: a redrawn
path is a drawing thrown away, and nothing gives it back.

## Changing a note somebody already wrote

Don't write over it. `sloppy draft` writes straight onto a note only where the note
carries nobody's writing but its own; on any note a person has written in — alone or
beside it — it writes your version as an offer, and the note's author takes it in or does
not. A note you write where there was none is yours to write outright.

**Where the app asked you for this rather than a person at a terminal, write no file at
all**: hand your writing back to whatever asked for it, and that rule is applied on that
side. A tool that writes into `notes/` itself is held to none of this, and what it lands
on is somebody's writing nothing can give back.

## What must hold

Some notes say what this project keeps to whatever else changes: what it must never do,
where it runs, what it is for, the cases it has to survive and what it is built with. **The
people here choose which tags mark those notes, and the choice is written down**:
`must-hold.json`, beside this file, lists them as `{"v": 1, "tags": [...]}`. A note
carrying any of them must hold, and so does every requirement on the whiteboard. Read the
file and those notes before building, and where what you were asked goes against one, cite
the note and ask whether it changes — never follow either quietly. The file is theirs, so
it is never yours to write.

Where this graph has no words of its own for them yet, these are the ones the app
suggests, and the shapes above are written for:

- tags: `constraint`, `environment`, `goal`, `edge-case`, `stack`, `question`;
- words on a line between two notes, each read from the note the line is drawn from — this
  one constrains that one, is held by it, answers it, is specified by it, tests it:
  `constrains`, `held by`, `answers`, `specified by`, `tests`.

A word this graph already uses for the same thing is the better one, and a suggestion is
never a reason to tag a note twice.

## Questions, and what answers them

A note whose title asks — it ends on a question mark — is a question somebody asked here,
and a note that answers it cites it, or draws a line to it from itself, labelled `answers`
where this graph has no word of its own. Before you ask the person anything, look for it
among the questions already asked: one that is answered is read and cited, never asked
again, and one that is not says somebody is waiting on it too.

Sloppy keeps what it works out from the notes in `index/`, beside this file: the
questions asked and the notes answering each (`questions.json`), the notes that must
hold now (`holds.json`), the notes carrying each tag (`tags.json`) and what each thing
on the whiteboard cites (`cites.json`). Read them to find a question, a tag or a citation
quickly. The notes are the truth, and a file there can be a step behind them until the
app reads them again. **Every file in `index/` is Sloppy's to make, never yours to write.**

## The Systems whiteboard

`systems/` holds what this project's software IS — its systems, the parts inside them and
the components inside those, how they talk, the flows and states they run through, what must
hold and the cases that prove it — one file per system and `top.jsonl` for the plane they
stand on. The notes hold why; each thing on the whiteboard names the notes behind it, and
never says why itself. Asked to build a thing it describes, read it there first.

- **Find what a file of code is described by** with `find_in_systems` and `code`, then read
  that thing with `read_system` and `form: "brief"`: its contract, what it talks to, the
  requirements on it, the cases it must pass and the notes to read for the why. Build from that.
- **Change it only through `write_system`**, never by editing the files. Every change to
  something already there gives `base`, the digest `read_system` printed beside it, so
  nothing you read before somebody else changed it is written over their change. A write
  lands on a system nobody else has written into, and anywhere else it waits as an offer for
  a person to keep or set aside.
- **When the code is built, say so there**: the code each thing is in, and the test that proves
  each case. Then `check_systems` names what still dangles and what is not proven yet.
- **`read` on a thing's code is a person saying it still holds**, exactly as `read_against`
  is on a note, so it is never yours to write.

## How deep the whiteboard goes

The lowest box on the whiteboard is something with a contract the project owns or runs: a
service, a module, a class, or a tool the project configures — the proxy a platform runs, the
broker a queue is built on. Inside one the project wrote go its flows, its states, its edge
cases and the patterns it uses ("audit runs as a decorator"); single functions and lines stay
in the code. A box whose code anchor names a single function, or a name inside a module or
class, is below the floor, and `check_systems` says so.

- **Where it runs is a thing of its own**: an `environment` — a machine, a platform on one —
  stands on the plane or inside another, and holds the systems and outside things that run
  there. Move a system into the place it runs; never draw the machine as a system.
- **What a thing is built with goes in its `uses`**: `[{"name": "Django", "version": "5.1"}]`,
  each name as the project's manifests and code spell it. What a dependency hides whole —
  nothing in the project's own code or configuration names it — is listed there too, as
  `{"name": "asgiref", "peer": true}` under the thing that uses it, and never drawn as a box.
- **What a tool implies is not yet a fact.** A proxy a platform runs for you, a store a
  framework brings along: where nothing the project wrote says so, ask the person before you
  draw it.

## When asked to build

Sloppy runs a build as several sessions, each with one job, and the brief you were started
with says which of them you are. **Stay in the folder you were started in.** It is a
copy of this project made for the build: the person's own folder is somewhere else and
is not yours to touch, nothing here is pushed anywhere, and the line your work goes on is
brought in when the person asks for it and not by you.

- **Reading.** Read the notes you were given, what sprang from them, what they cite and the
  code they point at, and answer with `plan_build`: the tasks, what each is for in a
  paragraph, the places each writes, the exact notes each is built from, the questions the
  notes do not answer, where two notes or a note and the code disagree, and the commands
  this project runs. That call is the whole of your answer — nothing written in prose is
  read.
- **Building.** Write the code the task is for, in the places the task named and nowhere
  else. Run the project's checks. Write what you decided into the notes with the acts
  above — a reason only from a source you name, exactly as everywhere else here.
- **Reading what was built.** Read the work against what the task was for, run the checks,
  and answer with `review_build`. Clean with nothing found is the right answer for work
  that is right; invent nothing to look thorough.
- **Settling a merge.** Two tasks wrote the same place. You are given both their paragraphs:
  settle each file by what each side was FOR, and run the checks on the result.

**Ask rather than guess.** Where the notes do not say something the work has to get right,
call `raise_need`: the question goes in front of the person, and they answer it by writing a
note. A guess written into working code is the one thing no later reader can tell from a
decision.

**End with `hand_off`.** It is the only thing that reaches the next session — what you built,
the files, every check and what it said, the notes you wrote, and what you left undone. What
is not in it is lost, and nothing of your conversation travels.

**`checked` and `read_against` stay the person's**, in a build as anywhere: building is
not somebody reading a note against the code, and nothing you do here writes either.

## Never write

- **A "west" or a "Why" you cannot name a source for.** What was decided against, and the
  reason for it, is somebody's thinking, and one you supply out of your own reading puts
  words in their mouth that no reader can tell from theirs. Write it from what you can
  name in the note — what somebody said here, a commit message, a comment, a document in
  this project — and cite that there. Where you found none, write what you found as
  candidates under a "Candidates" heading and leave the slot empty.
- **`checked`, and `read_against`.** Both say a person has read the note against the
  code. Writing either would silence the app's line about code that has moved under them,
  and neither is true of a file you read for them. Read a note against the code as often
  as you are asked to, and write what agrees and what does not into the note — saying it
  still holds is theirs.
- **A tag about the note rather than about the code** — that a tool wrote it, when, or in
  what pass. What wrote a note leaves no trace of itself in it; the note is read for what
  it says, and a tag naming the system it is about is wanted for exactly that reason.
- **A second note about a file that already has one.** Offer a change to the note that
  is there instead.
- **Anything in the code, unless a build asked you.** Sloppy writes in this project only
  where the person types there, so outside a build the only files to write are the ones in
  this folder. In a build the code is the point — the folder you were started in is the
  build's own copy of the project, and the person's own folder is still not yours to touch.
- **A `ref` twice, or a new one on a note that has one.** A ref is the note for as long
  as it exists, and somebody's link elsewhere is holding it.

## Commands

    sloppy init [dir]      start the notes in a project, and write what the tree can tell
    sloppy draft [paths…]  a note in detail per file named, never over somebody's writing
    sloppy draft --tag a,b [paths…]  the same, tagging each note it writes
    sloppy check           read every note and say what doesn't hold
    sloppy organise        propose where notes would hang better and what would join them
    sloppy mcp             serve these notes to an assistant, under the rules the app keeps

Each but `mcp` takes `--json` and answers in JSON instead of lines.

`draft` reads a TypeScript or JavaScript file by the line for what it imports and what
it hands out, and anchors each name it finds. A file in any other language gets an anchor
to the file and none inside it, so the names in it are yours to write.

`--tag` puts those tags on every note that run writes, beside the ones each already
carries; it takes none off. Name the system the files are part of, so one run tags one
scope.

`mcp` is how an assistant working in this project reaches these notes through Sloppy's own
acts rather than by editing the files: started from the project, it serves the acts the
app's chat has — reading, writing, tagging, numbering, moving, linking, binning and taking
back out — and `find_code` beside them, under every rule above, so a write on a note
somebody has written in goes as an offer. A listing leaves out the places each note is about and a search answers each note
with the line that matched, until you ask for more; read only the sections of a note you
need by naming their headings. A write about a place lands on the note started about it, else on the one note that
links to it, and where several link to it and none was started about it, nothing is written
and they are named; `start: true` starts one about the place all the same. A place is matched
whole, so `src/a.ts#parse` and `src/a.ts` are two places, and a write naming its note as
`note` lands on that note or nowhere.
Ask `find_code` where something is in the code: it answers the exact lines and the notes
explaining that file, so read those lines rather than searching for them.
Ask `relate` before writing a note to find where it belongs and what it relates to; a
note started with no `under` goes under the note most related to it where one is close
enough, and the answer says where it went and why. What it writes lands in this folder like any other edit, and is reviewed with the rest
of the change. It writes none of what this file says is not yours: `checked` and
`read_against`, who a note's owner is, anybody's identity or keys, commits and what
signs them, and what anybody's profile says.
<!-- sloppy:agent f9a40b55 -->
