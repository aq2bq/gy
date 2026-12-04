gy keeps the state of work, up to the point a requirement is confirmed, as a graph. Every write is appended as one transaction, and an invalid write is refused when it is made.

A write that creates a node (`need add` / `question add` / `criterion add` / `decide` / `req add`) prints `id: <ID>` first, and `req add` with a `--ref` prints `id: <ID> (<ref>)`. Read the id from `--json` rather than from that line. Other writes answer with the ID you already know. A flag shown with `...` takes one value each time: repeat the flag (`--targets A --targets B`). Every write then prints `changed:`, `missing:`, `next:` and `unresolved:`, empty where it has nothing to say; `unresolved` names a `narrows` / `supersedes` mark an edit left without its passage.

Starting a repository:
  gy init <scope>                                      write gy.toml with one scope here; a gy.toml already here is reported, not touched; the upward search stops at .git
  gy scope add <NAME>                                  add a scope to the existing gy.toml; repeating a name succeeds without writing
        use one or more of A-Za-z0-9_-; the change is only in gy.toml and takes effect on the next command

Starting a session:
  gy handover [--scope <name>]
  gy next [--scope <name>]
  gy show <ID>

Reads:
  gy cheat                                             print this cheatsheet as it is: no gy.toml is looked for and it has no options
  gy show <ID|ref>... [--full]                         show nodes, with what each still lacks; --full includes all free attributes; a criterion only closed needs aimed at reads as withdrawn
  gy list [--scope <name>] [--type <kind>] [--status <status>] [--targets <ID>] [--grep <text>] [--actor <name>] [--since <seq|date>]   list nodes; with --actor / --since, list write units. --scope keeps only this scope (unknown names are refused); write units must point to a current visible node in it. Spelling ignores case. --since takes a seq (the writes after it, not including it) or a date (YYYY-MM-DD, from midnight where you are)
  gy next [--scope <name>]                             the needs whose prerequisites are settled, limited to the scope when given
  gy handover [--scope <name>]                         requirements in progress and the counts a session needs to resume, limited to the scope when given
  gy publish [--scope <name>] [--out <dir>]             the wiki a person reads on GitHub: one entry README per scope and a page per need and decision, the nodes each reaches in full, and loose.md for the rest
  gy serve                                              read the ledger in a browser: 127.0.0.1, GET only, no path that writes, until stopped. Opens the browser when started from a terminal

Sharing a ledger (experimental. remote set is the person's step: it writes the remote into gy.toml and uploads an existing ledger. The old names share / join / sync still work but are deprecated):
        linked worktrees use the main checkout's ledger when Git identifies it. If gy reports a missing remote for a shared ledger, copy the main checkout's remote setting into the worktree's gy.toml
  gy remote set <URL>                                  start sharing (experimental): checks the remote, writes remote into gy.toml, uploads an existing ledger, says how to protect it and how to invite
  gy remote join                                       join (experimental): what is needed and how to fix it, fetches the copy if the remote has one, says who you write as and what comes next. Idempotent
  gy remote sync                                       sync with the remote (experimental): fetch the copy, push what is not pushed, pull and rebase. On trouble, the cause and the way out
        ledger writes start a background sync. When the remote is empty, the first write's sync initializes it
        with both sides empty, manual sync reports nothing to sync (exit 2). Serve waits quietly for a record
        a successful sync repacks a copy with at least 64 MiB of loose Git objects. A packing failure is reported as a warning

Writes:
  A write that creates a node needs --scope <name> when gy.toml names more than one scope; a write to an existing node does not, and with one scope the only one is used.
  gy need add "<title>" --targets <AC>... [--spawned-by <D>] [--body-file <path>]
  gy need close <ID> --by fact|external --evidence <text>
        the close lists the criteria the need still targeted and left unmet, so you can satisfy them or notice a wrong close. Read later, a criterion only closed needs aimed at is withdrawn: the close's evidence is its reason, and handover and list --status unsatisfied leave it out
  gy question add "<title>" --decider <name> --options <text>... [--body-file <path>]        at least two options
  gy question close <ID> --by fact|decision|non-decision --evidence <text> [--decision <D>]
  gy criterion add "<title>" [--body-file <path>]
  gy criterion satisfy <AC> --evidence <text> [--revoke]
  gy req add "<title>" --need <N>... [--relies-on <D>]... [--targets <AC>]... [--ref <URL>] [--body-file <path>]
  gy req approve <ID|ref> --design <text> --heard-by <name> --evidence <text>
  gy req revise <ID> --reason <text> --source <text>
  gy req done <ID> --evidence <text>
  gy req cancel <ID> --reason <text> --source <text>
  gy decide "<title>" --scope-note <text> [--body-file <path>] [--closes <Q>]... [--serves <N|R|AC>]... [--relate <relation> <D> --mark <text>] [--source <text>]
        a decision needs what it is for: --serves a need, requirement, or criterion, --closes a question, or --relate it to a decision that has one. Without one the write is refused
        a decision is a judgement about what is being built. A review's verdict, a tool or branch to use, and a session's events are not decisions
        a decision written before this rule may serve nothing: tie it with link <D> serves <N|R|AC>, and handover counts what is left
        --mark is required with --relate narrows and supersedes, optional with widens and completes; given, it must be a passage in the older decision's body or scope note, or the write is refused
  gy link <from> <relation> <to> [--mark <text>] [--remove]
        relations: targets, filed-as, relies-on, depends-on, waits-on, raised, spawned-by, serves, narrows, widens, supersedes, completes. closes is written by decide --closes, not by link. When adding an edge (without --remove), --mark is required with narrows and supersedes and optional with the others; given, it must be a passage in the older decision's body or scope note, or the write is refused
        a removal that would leave a decision serving nothing is refused: tie it to another need, requirement, or criterion first (link <D> serves <N|R|AC>)
        to narrow several passages of the same older decision, repeat link for each distinct --mark; the same passage twice is refused. supersedes stays one edge per pair
        link <from> narrows <to> --remove --mark <text> removes just that stored passage; without --mark, several distinct passages are listed and the removal is refused. A single passage still needs no selector
  gy edit <ID> --reason <text> [--title <title>] [--body-file <path>] [--set k=v] [--append k=v]
        for a criterion wait: --set due=YYYY-MM-DD --set responsible=<who> --set then="<action>"
        free attributes are strings. --set overwrites, --set k= removes, --append adds one line
        Read free attributes with gy show <ID> --full (also with --json).
        --set scope=<name> moves the node to a scope in gy.toml. --set decision_scope=<text> records a missing scope note, once

        the edit is applied; a later decision's mark that stops resolving is named on unresolved:
        Criterion waits: due is the reader's local date. If unknown, record when you will decide it.
        responsible or then requires due; invalid dates are refused. Early satisfaction is allowed.
        show <AC> displays all three; handover lists due unmet criteria and summarizes future dates;
        next shows each ready need's targeted waits as due or waiting. Both reads honor --scope and --json.
  gy scope rename <old> <new>
        moves every node of the old scope to the new name and rewrites gy.toml, keeping comments and order
  gy retire <ID>... --reason <text> [--revoke]
        retires explicit IDs from every reading; --revoke restores them. Refuses active work and any edge between retired and visible nodes; select connected nodes together. Original text remains in the log and remote git
        the first retirement raises the ledger to format 5, which gy 2.x cannot read; update every shared-ledger member to 3.0.0 first. Restoring nodes keeps format 5
        without a scope filter, list --since / --actor and web history keep the retirement write's IDs and reason; show <ID> gives its sequence and restoration command. Textual ID references in surviving records stay verbatim
        repeating retirement or restoration already in effect is refused without a new write
  gy undo --reason <text>
        takes back the last write only. Typed again, it takes back the undo (redo). There is no way to take back two

gy.toml holds the scope names and, if you want, where publish writes. Keys outside a table come before the first [scopes.*]:

  output = "docs/publication"

  [scopes.myproject]

A write needs a name: if `GY_ACTOR` is already in the environment, use it and
do not change it; name yourself only when none is set. A read needs no name.
  export GY_ACTOR=<name>
