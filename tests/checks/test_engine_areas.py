"""The engine's areas are used from the top down: no new call from a lower area up to a higher one.

The engine (`crates/workroom/src/engine`) is one module of the program, so test_module_loops.py does not look inside
it. Each of its files has an area, and the areas stand one above another: a file may use its own and the ones below it.
A new file says its area itself, in the comment at its top (`//! Area: Finish.`), and nothing is added here: one list
of all files is a place where tasks that run side by side clash. `AREAS` has the order, and the files from before that.
`KNOWN` holds the calls that go up still, a line for each function called from a file. The list only gets shorter: a
new call up is not added to it, and whoever takes one out deletes its line. No total is written down anywhere: tasks
that run side by side would all change that one number, and clash.

A call is any use of a function by its name, called or handed on (`.map(clip)`), outside the tests. A method of `Engine`
belongs to the file it is written in. Uses of types and constants are not looked at, nor calls through a trait.

There is no Rust parser here, so names are followed as the compiler does (modules, `use`, `impl`), and what a method is
called on is worked out from the types that are written down: parameters, fields, what functions return. Where that says
nothing, a method that `Engine` has, and none of the engine's other types, is taken to be `Engine`'s. Any other is
passed over: a call of another type's method (`Extra::shown`), or of a name that several types have, is not seen where
the type of what it is called on cannot be worked out. To guess there would refuse honest work: a new `join` on one
type would make every `names.join(", ")` below it a call up.
"""

import re
import unittest
from pathlib import Path

from test_module_loops import NOT_CODE

ENGINE = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src" / "engine"

# From the bottom up. `NAME/` is a folder with every file in it. A new file is not added: it says its area itself.
AREAS = [
    ("Base", """acting glance mod named_files office org_files per_turn push_refused repeats said shell starting task_facts
        work_file parts/"""),
    ("Sandboxes", "git_view scratch"),
    ("Accounts and agents", """account_keys account_runs account_users accounts agents_page before_start budgets
        copilot_login launchers model_server offers placing probe program_runs rest runs_as serving task_agent track who_runs plan_usage/"""),
    ("Project setup", """adding allowed examples goals guidance instructions kept lead_choices levels links memory
        office_files org_examples orgs packages project_controls project_files prompts settings_page shares web"""),
    ("Checks", "cargos check check_ci check_fix check_line command_memory memory_watch own_words quick_check ready setup verdict"),
    ("Views", "abilities health news notices reading"),
    ("Finish", """after_finish base_remote big_copy clashing_files disk_room finish_combine finish_command finish_line
        made moved publish tasks tidy unkeep update_waits versions"""),
    ("Team", """chats leads mcp mcp_server new_task own_words/ask own_words/first proposals reach
        referred requests same_files find_said session_reading wait_for messages/"""),
    ("Workflow", "chat_files intake room_project rooms starts_after under_way workflows writer actions/"),
    ("Turns", """acp acp_used asking cuts gate lapses own_lists own_words/mend recover restart session standing stopping
        turn_line warm waits turn/ composer/"""),
    ("Upkeep", "archive backups clock opening space"),
]

# The calls that go up still: the file that calls, and the function. Sorted. Only ever take lines out. One change is no
# new line: when the code that calls moves to another file of its area, or the function that is called to another file,
# the line is changed to the new name.
KNOWN = """
account_users Engine::line_moved
account_users Engine::stop_running
accounts Engine::change_setting_from
accounts Engine::save_settings
accounts Engine::settings_view
actions/agents Engine::begin_turn_with
actions/agents composer::Extra::add
actions/mod Engine::begin_turn_with
actions/mod Engine::send_queued
actions/outcomes composer::Extra::shown
actions/project_check Engine::bringing_back
actions/status Engine::bringing_back
actions/status Engine::send_queued
agents_page orgs::usable
allowed Engine::gate_permission
allowed Engine::wait_for_person
big_copy Engine::commit_rest
budgets Engine::notice
budgets Engine::save_settings
check Engine::flow_check_look
check Engine::task_view
check actions::command_copy
check_ci publish::plain
check_fix Engine::begin_turn
check_fix Engine::big_words
check_fix Engine::lead_news
check_fix Engine::prompt_for
check_fix Engine::queued
check_line turn_line::memory
check_line turn_line::place_words
disk_room Engine::bringing_back
examples Engine::add_workflow
finish_line Engine::after_making
finish_line Engine::bringing_back
finish_line Engine::not_while_flowing
finish_line turn_line::place_words
guidance Engine::reading_for
health Engine::bringing_back_count
lead_choices Engine::after_of_new_task
lead_choices Engine::load_workflow
lead_choices Engine::project_workflow_view
lead_choices Engine::with_referred
lead_choices Engine::workflows_view
leads Engine::waits_view
links Engine::after_soon
links Engine::unblocked_soon
made Engine::flow_claim
made Engine::flow_starts
made Engine::leave_line
made actions::Claim::engine
mcp_server Engine::answer_sent
mcp_server Engine::ask_user
mcp_server Engine::asks_here
mcp_server asking::ask_tool
memory Engine::lead_project
memory Engine::workroom_server_for
memory_watch turn_line::memory
messages/deliver Engine::begin_turn_with
messages/deliver Engine::not_while_flowing
messages/deliver Engine::send
messages/deliver actions::Flow::of
messages/deliver actions::Flow::waiting_for_person
messages/mod actions::Flow::of
messages/mod actions::Flow::waiting_for_person
mod Engine::child_ended
mod Engine::messages_to_ended
mod Engine::org_of_subject
mod Engine::read_settled_notices
mod web::WebTools::note
mod workflows::follow_builtin
new_task Engine::after_claim
new_task Engine::after_of_new_task
new_task Engine::after_soon
new_task Engine::flow_after
new_task Engine::flow_hold
new_task Engine::flow_waits_after
new_task Engine::place_new_task
new_task actions::Cause::event
new_task actions::Cause::person
new_task composer::Extra::attached
new_task composer::Extra::shown
new_task composer::Extra::stored
new_task composer::attachments::attachments_of
new_task composer::valid_choice
notices Engine::lead_news
notices actions::Flow::of
notices actions::Flow::why
probe Engine::acp_first
probe acp::commands_offered
probe acp::takes_images
project_controls Engine::check_waits_again
project_controls Engine::stop_running
project_controls composer::valid_choice
quick_check Engine::remove_kept
reading Engine::finish_view
reading Engine::flow_view
reading Engine::open_proposals
reading Engine::requests_now
reading Engine::restart_view
reading Engine::same_files_view
reading Engine::say_line
reading Engine::waits_for
reading Engine::waits_view
reading actions::show_own_agent
reading composer::Extra::stored_in
reading composer::queue::queued_in
ready Engine::remove_kept
rest Engine::ask_taken_up
rest Engine::asked_again_in
rest Engine::asks_now
rest Engine::begin_turn_with
rest Engine::bringing_back
rest Engine::cut_why
rest Engine::send_queued
rest Engine::with_the_steps_behind
rest Engine::would_rest
rest composer::Extra::stored_ask
rest composer::Extra::whole_in
rest restart::told_cut_on_purpose
rooms Engine::begin_turn_with
rooms Engine::cut_why
rooms composer::Extra::add
rooms composer::Extra::attached
rooms composer::Extra::from_stored
rooms composer::Extra::keep_newest
rooms composer::Extra::shown
rooms composer::Extra::stored
rooms composer::attachments::attachments_of
runs_as Engine::begin_turn_with
runs_as Engine::flow_keep
runs_as Engine::flow_kept
runs_as Engine::line_moved
runs_as Engine::not_while_flowing
runs_as Engine::task_view
runs_as actions::own_agent_of
settings_page Engine::project_workflow_view
settings_page Engine::set_project_workflow
shares Engine::prompt_or_queue
shares Engine::versions_bind
shares Engine::versions_note
starts_after Engine::line_view
task_agent Engine::org_limits
task_agent Engine::org_of_task
task_agent Engine::packages_bind
task_agent Engine::record_lines
task_agent Engine::shared_binds
task_agent Engine::tools_changed_by_hand
task_agent Engine::versions_bind
tasks Engine::after_making
tasks Engine::ask_writer
tasks Engine::begin_turn_with
tasks Engine::commit_rest
tasks Engine::flow_keep
tasks Engine::not_while_flowing
tasks Engine::out_of_line
tasks Engine::reopen_in_workflow
tasks Engine::reopens_in_place
tasks Engine::start_before
tasks Engine::stop_bringing_back
tasks Engine::stop_check_wait
tasks Engine::stop_command
tasks Engine::who_combines
tasks actions::Flow::of
tasks actions::Flow::waiting_for_person
tasks composer::Extra::stored_in
tasks warm::end_kept
track orgs::usable
update_waits Engine::not_while_flowing
versions Engine::commit_rest
versions Engine::not_while_flowing
web Engine::running_turn
who_runs Engine::forget_writers_conversation
who_runs Engine::line_moved
writer Engine::begin_turn_with
writer composer::Extra::from_stored
writer composer::Extra::stored_in
"""

# How a file says its area: a line of the comment at its top. In a folder's `mod.rs` it holds for the whole folder.
SAID = re.compile(r"\A(?://!.*\n)*?//! Area: ([^\n]*?)\.?\n")
NEARLY = re.compile(r"^//!? *area:", re.IGNORECASE | re.MULTILINE)
TOKEN = re.compile(r"\w+|::|->|=>|\.\.|[^\s\w]")
WORD = re.compile(r"[A-Za-z_]\w*")
OPEN, CLOSE = {"(", "[", "{"}, {")", "]", "}"}
OUT = ("out", None)  # what a name stands for when it is not the engine's
# Methods that hand on what they are called on, as far as its type goes.
SAME = set("""as_deref as_mut as_ref borrow clone cloned expect iter iter_mut into_iter lock ok ok_or ok_or_else read
    take to_owned unwrap unwrap_or unwrap_or_default unwrap_or_else upgrade get get_mut first last next values
    map_err filter find""".split())
# Functions that do so with what they are given.
WRAPS = {"Some", "Ok", "clone", "downgrade", "from", "lock", "new", "replace", "take"}
# Methods that hand what they are called on to a closure.
HANDS = set("and_then any all filter find for_each is_none_or is_ok_and is_some_and map map_or map_or_else".split())
# Methods of `Engine` whose name a type of another crate has too: not taken for `Engine`'s where the type is not known.
# When this test names a call of a method of `Engine` that is not one, the method's name belongs here.
OTHERS = {"report"}
KEYWORDS = set("""as async await break const continue dyn else enum fn for if impl in let loop match mod move mut pub
    ref return static struct trait type unsafe use where while""".split())


class Scope:
    """A module, or a function with names of its own inside it."""

    def __init__(self, path: str, parent=None, around=None):
        self.path, self.parent, self.around = path, parent, around
        self.items: dict[tuple[str, str], tuple] = {}  # (kind of name, name) -> what it is; "t": modules and types
        self.uses: dict[str, list[list[str]]] = {}
        self.globs: list[list[str]] = []


class Function:
    def __init__(self, file: str, name: str, owner, scope: Scope, params: list[str], gives: list[str]):
        self.file, self.name, self.owner, self.scope, self.params, self.gives = file, name, owner, scope, params, gives

    def shown(self) -> str:
        """Its name as Rust says it, from the engine's top. `Engine` is spread over many files: its methods have no
        file in their name, and stay the same when they move."""
        return "::".join(p for p in (self.owner or self.scope.path, self.name) if p)


class Tokens(list):
    """A file's words and signs, with the place of each bracket's other half."""

    def __init__(self, tokens):
        super().__init__(tokens)
        self.pairs: dict[int, int] = {}
        opened = []
        for i, token in enumerate(self):
            if token in OPEN:
                opened.append(i)
            elif token in CLOSE and opened:
                self.pairs[i] = opened.pop()
                self.pairs[self.pairs[i]] = i


def tokens_of(text: str) -> list[str]:
    return TOKEN.findall(NOT_CODE.sub(lambda m: " " if m[0][0] == "/" else " 0 ", text))


def past(tokens: Tokens, at: int) -> int:
    """The place after the bracket that closes the one at `at`."""
    return tokens.pairs.get(at, len(tokens)) + 1


def until(tokens: Tokens, at: int, ends: set[str]) -> int:
    """The place of the next of `ends` that is in no bracket opened after `at`."""
    while at < len(tokens) and tokens[at] not in ends:
        at = past(tokens, at) if tokens[at] in OPEN else at + 1
    return at


def without_tests(tokens: Tokens) -> Tokens:
    """The code without what is marked `#[cfg(test)]`."""
    kept, at, mark = [], 0, ["#", "[", "cfg", "(", "test", ")", "]"]
    while at < len(tokens):
        if tokens[at] != "#" or tokens[at:at + 7] != mark:
            kept.append(tokens[at])
            at += 1
            continue
        at += 7
        while tokens[at:at + 1] == ["#"]:
            at = past(tokens, at + 1)
        # A marked field ends at its comma, or with the braces it stands in; a marked item at its `;` or its own braces.
        item = {"enum", "fn", "impl", "let", "mod", "struct", "trait", "use"} & set(tokens[at:at + 8])
        at = until(tokens, at, {";", "{"} if item else {";", "{", ",", "}"})
        if tokens[at:at + 1] == ["{"]:
            at = past(tokens, at)
        elif tokens[at:at + 1] != ["}"]:
            at += 1
    return Tokens(kept)


def paths_in(tokens: list[str]) -> list[tuple[str, list[str]]]:
    """Each name a `use` brings in, with its whole path; `*` for all of a module's."""
    found = []

    def read(at: int, before: list[str]) -> int:
        path, name = list(before), None
        while at < len(tokens) and tokens[at] not in (",", "}"):
            if tokens[at] == "{":
                at += 1
                while at < len(tokens) and tokens[at] != "}":
                    at = read(at, path)
                    at += tokens[at:at + 1] == [","]
                return at + 1
            if tokens[at] == "as":
                name, at = tokens[at + 1], at + 1
            elif tokens[at] != "::":
                path.append(tokens[at])
            at += 1
        if path[-1] == "self" and len(path) > 1:
            path.pop()
        found.append((name or path[-1], path))
        return at

    read(0, [])
    return found


class Engine:
    """The engine's source, read: its functions, and who calls them."""

    def __init__(self, sources: dict[str, str]):
        """`sources`: the text of each file, by its name in the engine's folder without `.rs`."""
        self.top = Scope("")
        self.modules = {"": self.top}
        self.methods: dict[str, dict[str, Function]] = {}
        self.fields: dict[tuple[str, str], tuple[Scope, list[str]]] = {}
        self.pending: list[tuple] = []
        self.stretches: list[tuple] = []
        for file in sorted(sources, key=lambda f: (f != "mod", f)):
            path = "" if file == "mod" else file.removesuffix("/mod").replace("/", "::")
            self.read(file, without_tests(Tokens(tokens_of(sources[file]))), self.module(path))
        for scope, words, function in self.pending:
            kind, owner = self.resolve(scope, "t", words)
            if kind == "type":
                function.owner = owner
                self.methods.setdefault(owner, {})[function.name] = function
        self.owners: dict[str, list[Function]] = {}
        for methods in self.methods.values():
            for name, function in methods.items():
                if "self" in function.params[:4]:  # Without it (`Engine::open`) nothing calls it after a dot.
                    self.owners.setdefault(name, []).append(function)

    def module(self, path: str) -> Scope:
        if path not in self.modules:
            above, _, name = path.rpartition("::")
            parent = self.module(above)
            self.modules[path] = Scope(path, parent)
            parent.items["t", name] = ("mod", self.modules[path])
        return self.modules[path]

    # ------------------------------------------------------------------ what is written where

    def read(self, file: str, tokens: list[str], module: Scope) -> None:
        """Take in a file's items, and cut it into stretches of code that see the same names."""
        # What each open brace began: the names seen in it, the type its `impl` is for, and the function it is in.
        stack = [(module, None, None)]
        began, at, size = 0, 0, len(tokens)

        def turn_to(here: int, context=None) -> None:
            nonlocal began
            self.stretches.append((file, tokens, began, here, *stack[-1]))
            began = here
            if context:
                stack.append(context)
            else:
                stack.pop()

        while at < size:
            token = tokens[at]
            scope, impl, function = stack[-1]
            if token == "{":
                stack.append(stack[-1])
            elif token == "}" and len(stack) > 1:
                if stack[-1] is stack[-2]:
                    stack.pop()
                else:
                    turn_to(at)
            elif token == "use" and (not at or tokens[at - 1] in (";", "{", "}", "]", ")", "pub")):
                end = until(tokens, at, {";"})
                # A group's braces are part of the `use`: `until` steps over them.
                for name, path in paths_in(tokens[at + 1:end]):
                    if name == "*":
                        scope.globs.append(path[:-1])
                    elif name != "_":
                        scope.uses.setdefault(name, []).append(path)
                self.stretches.append((file, tokens, began, at, *stack[-1]))
                began = at = end
                continue
            elif token == "mod" and at + 2 < size and tokens[at + 2] == "{":
                inner = self.module("::".join(p for p in (scope.path, tokens[at + 1]) if p))
                turn_to(at + 3, (inner, None, None))
                at += 3
                continue
            elif token in ("struct", "enum", "trait", "type", "union") and WORD.fullmatch(tokens[at + 1]):
                name = tokens[at + 1]
                if token == "type":
                    if not impl:
                        # Another name for a type: what it stands for, when that is plain.
                        stop = until(tokens, at, {";"})
                        same = tokens[at + 3:stop] if tokens[at + 2] == "=" else []
                        scope.items["t", name] = ("alias", (scope, same))
                else:
                    owner = "::".join(p for p in (scope.path, name) if p)
                    scope.items["t", name] = ("type", owner)
                    if token == "struct":
                        at = self.read_fields(tokens, at + 2, owner, scope)
                        continue
            elif token in ("static", "const") and tokens[at + 2:at + 3] == [":"]:
                scope.items["v", tokens[at + 1]] = ("value", (scope, tokens[at + 3:until(tokens, at, {"=", ";"})]))
            elif token == "impl" and (not at or tokens[at - 1] in (";", "{", "}", "]", "unsafe")):
                end = until(tokens, at, {"{"})
                head = tokens[at + 1:end]
                if "where" in head:
                    head = head[:head.index("where")]
                ways = [i for i, t in enumerate(head) if t == "for" and head[i + 1:i + 2] != ["<"]]
                turn_to(end + 1, (scope, (self.path_at(head, ways[0] + 1 if ways else self.past_generics(head, 0)),
                                          bool(ways)), None))
                at = end + 1
                continue
            elif token == "fn" and at + 1 < size and WORD.fullmatch(tokens[at + 1]):
                at = self.read_function(file, tokens, at, stack, turn_to)
                continue
            at += 1
        self.stretches.append((file, tokens, began, size, *stack[-1]))

    def read_function(self, file, tokens, at, stack, turn_to) -> int:
        scope, impl, around = stack[-1]
        name = tokens[at + 1]
        params = until(tokens, at, {"("})
        after = past(tokens, params)
        end = until(tokens, after, {"{", ";"})
        gives = tokens[after:end]
        function = Function(file, name, None, scope, Tokens(tokens[params + 1:after - 1]),
                            gives[:gives.index("where")] if "where" in gives else gives)
        if impl and not around:
            if not impl[1]:
                self.pending.append((scope, impl[0], function))
        else:
            scope.items["v", name] = ("fn", function)
        if tokens[end:end + 1] == ["{"]:
            inner = Scope(scope.path, scope.parent, scope)
            turn_to(end + 1, (inner, impl, function))
        return end + 1

    def read_fields(self, tokens, at, owner, scope) -> int:
        at = until(tokens, at, {";", "{", "("})
        if tokens[at:at + 1] != ["{"]:
            return at
        end = past(tokens, at)
        at += 1
        while at < end - 1:
            if tokens[at] == "#":
                at = past(tokens, at + 1)
                continue
            stop = self.next_comma(tokens, at, end - 1)
            colon = until(tokens, at, {":"})
            if colon < stop:
                self.fields[owner, tokens[colon - 1]] = (scope, tokens[colon + 1:stop])
            at = stop + 1
        return end

    @staticmethod
    def next_comma(tokens, at, end) -> int:
        """The next comma that is in no bracket, `<` and `>` too."""
        depth = 0
        while at < end:
            token = tokens[at]
            if token in OPEN:
                at = past(tokens, at)
                continue
            depth += (token == "<") - (token == ">")
            if token == "," and depth <= 0:
                return at
            at += 1
        return end

    @staticmethod
    def past_generics(tokens, at) -> int:
        if tokens[at:at + 1] != ["<"]:
            return at
        depth = 0
        for i in range(at, len(tokens)):
            depth += (tokens[i] == "<") - (tokens[i] == ">")
            if not depth:
                return i + 1
        return len(tokens)

    @staticmethod
    def path_at(tokens, at) -> list[str]:
        words = []
        while at < len(tokens) and not WORD.fullmatch(tokens[at]):
            at += 1
        while at < len(tokens) and WORD.fullmatch(tokens[at]):
            words.append(tokens[at])
            if tokens[at + 1:at + 2] != ["::"]:
                break
            at += 2
        return words

    # ------------------------------------------------------------------ what a name stands for

    def resolve(self, scope: Scope, kind: str, words: list[str], seen=frozenset()) -> tuple:
        """What a path stands for, seen from `scope`: a module, a type, a function, or `OUT`. `kind` is "t" for a
        module or a type, "v" for a function: Rust keeps the two apart, and one name can be both."""
        while scope.around and words[0] in ("super", "self"):
            scope = scope.around
        first, rest = words[0], words[1:]
        if first == "crate":
            if rest[:1] != ["engine"]:
                return OUT
            here, rest = ("mod", self.top), rest[1:]
        elif first == "self":
            here = ("mod", scope)
        elif first == "super":
            if not scope.parent:
                return OUT
            here = ("mod", scope.parent)
        else:
            here = self.find(scope, "t" if rest else kind, first, seen)
        for i, word in enumerate(rest):
            if here[0] == "mod":
                if word == "super":
                    here = ("mod", here[1].parent) if here[1].parent else OUT
                else:
                    here = self.find(here[1], kind if i == len(rest) - 1 else "t", word, seen)
            elif here[0] == "type" and i == len(rest) - 1 and word in self.methods.get(here[1], {}):
                here = ("fn", self.methods[here[1]][word])
            else:
                return OUT
        return here

    def find(self, scope: Scope, kind: str, name: str, seen=frozenset()) -> tuple:
        """What a name stands for in a scope: its own items, then what `use` brings in, then what `*` does."""
        if (scope, kind, name) in seen:
            return OUT
        seen = seen | {(scope, kind, name)}
        if (kind, name) in scope.items:
            return scope.items[kind, name]
        for path in scope.uses.get(name, []):
            # A `use` whose path does not begin with one of the engine's names brings in something of another crate.
            found = self.resolve(scope, kind, path, seen)
            if found != OUT:
                return found
            if kind == "t" and self.resolve(scope, "v", path, seen) == OUT:
                return OUT
            if kind == "v" and self.resolve(scope, "t", path, seen) == OUT:
                return OUT
        for path in scope.globs:
            where = self.resolve(scope, "t", path, seen)
            if where[0] == "mod" and where[1] is not scope:
                found = self.find(where[1], kind, name, seen)
                if found != OUT:
                    return found
        return self.find(scope.around, kind, name, seen) if scope.around else OUT

    def type_in(self, scope: Scope, tokens: list[str], own=None):
        """The first of the engine's types that a written type names (`&Arc<Engine>`: `Engine`)."""
        at = 0
        while at < len(tokens):
            if not WORD.fullmatch(tokens[at]) or at and tokens[at - 1] == "'":
                at += 1
                continue
            words = self.path_at(tokens, at)
            if words == ["Self"] and own:
                return own
            found = self.resolve(scope, "t", words)
            if found[0] == "alias":
                found = ("type", self.type_in(*found[1]))
            if found[0] == "type" and found[1]:
                return found[1]
            at += 2 * len(words) - 1
        return None

    # ------------------------------------------------------------------ who calls what

    def calls(self) -> set[tuple[str, Function]]:
        """Each function of the engine's that a file uses, with that file, once."""
        found = set()
        for file, tokens, start, end, scope, impl, function in self.stretches:
            own = None
            if impl:
                kind, name = self.resolve(scope, "t", impl[0])
                own = name if kind == "type" else None
            reader = Reader(self, tokens, start, end, scope, own, function)
            found.update((file, called) for called in reader.functions())
        return found


class Reader:
    """One stretch of code: a function's body, or what stands between functions."""

    def __init__(self, engine: Engine, tokens, start, end, scope, own, function):
        self.engine, self.tokens, self.start, self.end = engine, tokens, start, end
        self.scope, self.own, self.function = scope, own, function
        self.names = None

    def functions(self):
        tokens, engine = self.tokens, self.engine
        at = self.start
        while at < self.end:
            token = tokens[at]
            if not (token[0].isalpha() or token[0] == "_"):
                at += 1
                continue
            before = tokens[at - 1] if at else ""
            after = tokens[at + 1] if at + 1 < len(tokens) else ""
            if before == ".":
                if token in engine.owners and after in ("(", "::"):
                    called = self.method(at)
                    if called:
                        yield called
                at += 1
                continue
            if after == "::" and before != "::":
                words = self.engine.path_at(tokens, at)
                at += 2 * len(words) - 1
                if words[0] == "Self" and self.own and len(words) == 2:
                    called = engine.methods.get(self.own, {}).get(words[1])
                    if called:
                        yield called
                elif len(words) > 1:
                    kind, called = engine.resolve(self.scope, "v", words)
                    if kind == "fn":
                        yield called
                continue
            at += 1
            if token in KEYWORDS or before in ("fn", "::", "'") or after not in ("(", ")", ",", ";", "}"):
                continue
            kind, called = engine.find(self.scope, "v", token)
            if kind == "fn" and token not in (self.locals() if after != "(" else self.locals() and self.closures):
                yield called

    def method(self, at: int):
        """The engine's method called by its name at `at`, after a dot."""
        name, owners = self.tokens[at], self.engine.owners
        known, owner = self.type_before(at - 1)
        if known:
            return self.engine.methods.get(owner, {}).get(name)
        return owners[name][0] if [f.owner for f in owners[name]] == ["Engine"] and name not in SAME | OTHERS else None

    def bind(self, name: str, at: int, known: tuple[bool, str | None], callable_too=False) -> None:
        self.names.setdefault(name, []).append((at, known))
        if callable_too:
            self.closures.add(name)

    def local(self, name: str, at: int):
        """What is known of the type that the function's own name has at `at`; None when it has no such name."""
        before = [known for bound, known in self.locals().get(name, []) if bound <= at]
        return before[-1] if before else None

    def locals(self) -> dict:
        """The function's own names, each with where it is bound and what is known of its type there."""
        if self.names is None:
            self.names, self.closures = {}, set()
            if self.function:
                self.take_params(self.function.params, self.function.scope, self.start)
            self.take_bound()
        return self.names

    def take_params(self, params, scope, here) -> None:
        at = 0
        while at < len(params):
            stop = self.engine.next_comma(params, at, len(params))
            colon = until(params, at, {":"})
            if colon < stop:
                kind = self.engine.type_in(scope, params[colon + 1:stop], self.own)
                for word in params[at:colon]:
                    if WORD.fullmatch(word) and word not in KEYWORDS:
                        self.bind(word, here, (True, kind), True)
            else:
                # A closure's, with no type written.
                for word in params[at:stop]:
                    if word[0].islower() and word not in KEYWORDS:
                        self.bind(word, here, (False, None), True)
            at = stop + 1

    def take_bound(self) -> None:
        """Names that `let`, `for`, a closure and the arms of a `match` bind."""
        tokens, at = self.tokens, self.start
        while at < self.end:
            token = tokens[at]
            if token in ("let", "for") and tokens[at + 1] != "<":
                stop = at + 1
                while stop < self.end and tokens[stop] not in ("=", ";", "in"):
                    stop += 1
                self.take_pattern(at + 1, stop)
                at = stop
            elif token == "|" and tokens[at - 1] in ("(", ",", "=", "move", "{", ";", "=>", "return"):
                stop = at + 1
                while stop < self.end and tokens[stop] != "|":
                    stop += 1
                self.take_params(Tokens(tokens[at + 1:stop]), self.scope, at)
                if stop == at + 2 and tokens[at - 1] == "(" and tokens[at - 2] in HANDS and tokens[at - 3] == ".":
                    self.bind(tokens[at + 1], at, self.type_before(at - 3))
                at = stop
            elif token == "=>":
                # Back to where the arm's pattern began, into its brackets and no others.
                back, last = at - 1, ""
                while back > self.start and tokens[back] not in (",", "{", ";", "=>") \
                        and (tokens[back] != "}" or last in ("", "if", "|")):
                    first = tokens.pairs.get(back, back) if tokens[back] in CLOSE else back
                    for i in range(first, back + 1):
                        word = tokens[i]
                        if word[0].islower() and word not in KEYWORDS and tokens[i + 1] not in ("(", "::", ":"):
                            self.bind(word, first, (False, None))
                    last, back = tokens[back], first - 1
            at += 1

    def take_pattern(self, start: int, stop: int) -> None:
        """What a `let` or a `for` binds: its pattern goes from `start` to `stop`, and its value comes after."""
        tokens = self.tokens
        colon = min(until(tokens, start, {":"}), stop)
        names = [i for i in range(start, colon) if (tokens[i][0].islower() or tokens[i][0] == "_")
                 and tokens[i] not in KEYWORDS and tokens[i + 1] != "::"]
        value = stop + 1
        known = (False, None)
        if colon < stop:
            known = (True, self.engine.type_in(self.scope, tokens[colon + 1:stop], self.own))
        elif stop < self.end and tokens[stop] != ";":
            if len(names) == 1:
                known = self.type_before(self.value_end(value))
            elif tokens[start] == "(" and tokens[value] == "(":
                # Several at once, each from its own value.
                at, last = value + 1, past(tokens, value) - 1
                for i in names:
                    end = self.engine.next_comma(tokens, at, last)
                    self.bind(tokens[i], stop, self.type_before(end), True)
                    at = end + 1
                return
        closure = tokens[value:value + 1] and tokens[value] in ("|", "move", "&")
        for i in names:
            # From here on: the value itself may still use an outer thing of the same name.
            self.bind(tokens[i], stop, known, closure)

    def value_end(self, at: int) -> int:
        """The place after the value that begins at `at`: of a `let`, an `if let`, a `for`."""
        tokens = self.tokens
        if tokens[at] == "match":
            # `match X { Ok(x) => x, .. }`: what X holds.
            end = until(tokens, at, {"{"})
            plain = tokens[end + 2:end + 6:3] == ["(", "=>"] and tokens[end + 3] == tokens[end + 6]
            return end if plain else self.start
        if tokens[at] in ("if", "unsafe", "{"):
            return self.start
        return until(self.tokens, at, {";", "{", "else", "&&"} if self.tokens[at] != "&" else {";", "{", "else"})

    def type_before(self, end: int) -> tuple[bool, str | None]:
        """Whether the type of the value that ends before `end` is known, and which of the engine's it is (None: a
        type of another crate)."""
        tokens, engine = self.tokens, self.engine
        at = end - 1
        while at > self.start and tokens[at] == "?":
            at -= 1
        if at < self.start:
            return False, None
        token = tokens[at]
        if token == "]":
            return self.type_before(tokens.pairs.get(at, 0))
        if token == ")":
            opened = tokens.pairs.get(at, 0)
            name = tokens[opened - 1]
            if opened - 1 < self.start or not WORD.fullmatch(name) or name in KEYWORDS:
                return self.type_before(at) if at - 1 > opened else (False, None)
            if tokens[opened - 2] == ".":
                known, owner = self.type_before(opened - 2)
                method = engine.methods.get(owner, {}).get(name) if known else None
                if method:
                    return True, engine.type_in(method.scope, method.gives, method.owner)
                return (known, owner) if name in SAME or not owner else (False, None)
            words = [name]
            back = opened - 2
            while tokens[back] == "::" and WORD.fullmatch(tokens[back - 1]):
                words.insert(0, tokens[back - 1])
                back -= 2
            if words[0] == "Self" and self.own:
                called = engine.methods.get(self.own, {}).get(name)
                kind = "fn" if called else "out"
            else:
                kind, called = engine.resolve(self.scope, "v", words)
            if name in WRAPS and at - 1 > opened and (kind != "fn" or name == "lock"):
                return self.type_before(at)
            if kind == "fn":
                return True, engine.type_in(called.scope, called.gives, called.owner)
            # `Extra::default()`, which no `impl` here holds.
            kind, owner = engine.resolve(self.scope, "t", words[:-1]) if len(words) > 1 else OUT
            return (True, owner) if kind == "type" else (len(words) > 1, None)
        if token == "}":
            # A value written out, as in `Arc::new(Engine { .. })`.
            opened = tokens.pairs.get(at, 0)
            return self.type_before(opened) if tokens[opened - 1][0].isupper() else (False, None)
        if token == "self":
            return True, self.own
        if not WORD.fullmatch(token):
            return False, None
        if tokens[at - 1] == ".":
            known, owner = self.type_before(at - 1)
            if known and (owner, token) in engine.fields:
                return True, engine.type_in(*engine.fields[owner, token])
            return False, None
        known = self.local(token, at)
        if known:
            return known
        words = [token]
        while tokens[at - 1] == "::" and WORD.fullmatch(tokens[at - 2]):
            words.insert(0, tokens[at - 2])
            at -= 2
        kind, found = engine.resolve(self.scope, "v", words)
        if kind == "value":
            return True, engine.type_in(*found)
        # A value written out: `Extra { .. }`.
        kind, found = ("type", self.own) if words == ["Self"] else engine.resolve(self.scope, "t", words)
        return (True, found) if kind == "type" else (False, None)


def sources_in(folder: Path) -> dict[str, str]:
    """The text of each of the engine's files that is not all tests, by its name in the folder without `.rs`. All tests
    are a file or folder `tests` and a file `NAME_tests.rs`."""
    names = {f: f.relative_to(folder).with_suffix("") for f in folder.rglob("*.rs")}
    return {n.as_posix(): f.read_text(encoding="utf-8") for f, n in names.items()
            if "tests" not in n.parts and not n.name.endswith("_tests")}


def name_of(file: str, named) -> str:
    """The name in `named` that holds for a file: its own, else the nearest folder's, else its first folder."""
    folders = file.split("/")[:-1]
    names = [file, *("/".join(folders[:n]) + "/" for n in range(len(folders), 0, -1))]
    return next((name for name in names if name in named), names[-1])


def places_of(sources: dict[str, str], areas=AREAS) -> tuple[dict[str, int], list[str]]:
    """Each file's area, as its number from the bottom, and what is wrong with where the files say they belong."""
    named: dict[str, int] = {}
    wrong = []
    order = [area for area, _ in areas]
    for number, (_, names) in enumerate(areas):
        for name in names.split():
            if name in named:
                wrong.append(f"{name} is in two areas: {order[named[name]]} and {order[number]}")
            named[name] = number
    listed = set(named)
    for file, text in sorted(sources.items()):
        said = SAID.match(text)
        name = file.removesuffix("mod") if file.endswith("/mod") else file
        if said and said[1] not in order:
            wrong.append(f"{file}.rs says that its area is {said[1]}, and there is none of that name: "
                         f"{', '.join(order)}")
        elif said and name in listed:
            wrong.append(f"{file}.rs says its area itself, so take {name} out of AREAS")
        elif said:
            named[name] = order.index(said[1])
        elif NEARLY.search(text):
            wrong.append(f"{file}.rs seems to say its area, but not as `//! Area: {order[-1]}.` in the comment at its top")
    places = {}
    for file in sorted(sources):
        name = name_of(file, named)
        if name in named:
            places[file] = named[name]
        elif not SAID.match(sources[file]):
            wrong.append(f"{file}.rs has no area: say the one whose work it does in the comment at its top, as in "
                         f"`//! Area: {order[-1]}.` ({', '.join(order)}, from the bottom up)")
    here = {name_of(f, named) for f in sources}
    wrong += [f"{name} is in AREAS and not in the engine's folder: take it out" for name in sorted(listed - here)]
    return places, wrong


def calls_up(sources: dict[str, str], places: dict[str, int]) -> dict[str, tuple[str, Function]]:
    """The calls from a file to a function of a higher area, by their line in `KNOWN`."""
    return {f"{file} {called.shown()}": (file, called) for file, called in Engine(sources).calls()
            if places[file] < places[called.file]}


def wrong_in(sources: dict[str, str], known: list[str], areas=AREAS) -> str:
    """What is to be put right, in words for whoever made the change; empty when nothing is."""
    places, wrong = places_of(sources, areas)
    if wrong:
        return "the engine's areas do not fit its files:\n  " + "\n  ".join(wrong)
    area = lambda file: areas[places[file]][0]
    up = calls_up(sources, places)
    said = []
    gone = sorted(set(known) - up.keys())
    # A call that moved: the line it is now, and the one that is gone. The code that calls went to another file of its
    # area, or else the function that is called to another file (`Engine`'s methods have no file in their name).
    moved = {}
    last = lambda name: name.rpartition("::")[2]
    for same in (lambda g, name, file, now: name == now and places.get(g) == places[file],
                 lambda g, name, file, now: g == file and last(name) == last(now) and "Engine::" not in name + now):
        for line, (file, called) in sorted(up.items()):
            before = [g for g in gone if g not in moved.values() and same(*g.split(), file, called.shown())]
            if line not in known and line not in moved and before:
                moved[line] = before[0]
    new = [f"{file}.rs ({area(file)}) calls {called.shown()}, which is in {called.file}.rs ({area(called.file)})"
           for line, (file, called) in sorted(up.items()) if line not in known and line not in moved]
    if new:
        said += ["a lower area of the engine calls a higher one:", *(f"  {n}" for n in new),
                 "An area uses only the ones below it. Move the helper that is called down, to the caller's area or a",
                 "lower one, or move the caller up. Do not add a line to KNOWN: it only gets shorter. (Is the method",
                 "that is called another type's, with the same name? Then this test read it wrong: see OTHERS.)"]
    if moved:
        said += ["these calls up moved: the code that calls, or the function that is called, is in another file now.",
                 "Change the line of each in KNOWN in this test to the new one, in its sorted place:",
                 *(f"  {old}  ->  {now}" for now, old in moved.items())]
    gone = [line for line in gone if line not in moved.values()]
    if gone:
        said += ["these calls up are gone, which is what we want. Delete their lines from KNOWN in this test:",
                 *(f"  {line}" for line in gone)]
    if known != sorted(set(known)):
        said.append("the lines of KNOWN are to be sorted, each there once")
    return "\n".join(said)


# A small engine for the tests below.
SMALL = [("Base", "mod words"), ("Checks", "check"), ("Turns", "queue turn/")]
FILES = {
    "mod": "use std::sync::Arc;\nmod check; mod queue; mod turn; mod words;\n"
           "pub struct Engine { lines: queue::Lines }\nimpl Engine { fn row(&self) {} }\n",
    "words": "pub(super) fn clip(t: &str) -> &str { t }\n",
    "check": "use super::*;\nimpl Engine { fn check(&self) { self.row(); words::clip(\"a\"); self.again(); } "
             "fn again(&self) {} }\n",
    "queue": "use super::*;\npub(super) struct Lines;\nimpl Lines { pub fn go(&self) {} pub fn len(&self) {} }\n"
             "impl Engine { fn go(&self) { self.check(); } fn wait_in_line(&self) {} }\n",
    "turn/mod": "use super::*;\npub(super) fn begin(e: &Engine) { e.check() }\n"
                "pub(super) fn cut(t: &str) -> &str { t }\n",
}


class EngineAreas(unittest.TestCase):
    def test_each_file_has_an_area_and_no_new_call_goes_up(self):
        sources = sources_in(ENGINE)
        self.assertGreater(len(sources), 50, "the engine's files were not found")
        wrong = wrong_in(sources, KNOWN.strip().splitlines())
        self.assertFalse(wrong, "\n" + wrong)

    def up_from_check(self, code: str) -> list[str]:
        """The calls up of the small engine when its lower file `check` holds this code too."""
        sources = {**FILES, "check": FILES["check"] + code}
        return sorted(calls_up(sources, places_of(sources, SMALL)[0]))

    def test_a_new_call_up_is_named_with_what_to_do(self):
        self.assertEqual(wrong_in(FILES, [], SMALL), "")
        sources = {**FILES, "check": FILES["check"] + "impl Engine { fn new(&self) { self.wait_in_line(); } }"}
        said = wrong_in(sources, [], SMALL)
        self.assertIn("check.rs (Checks) calls Engine::wait_in_line, which is in queue.rs (Turns)", said)
        self.assertIn("Move the helper that is called down", said)
        self.assertEqual(wrong_in(sources, ["check Engine::wait_in_line"], SMALL), "")

    def test_a_call_that_is_gone_is_to_lose_its_line(self):
        said = wrong_in(FILES, ["check Engine::wait_in_line"], SMALL)
        self.assertIn("Delete their lines from KNOWN in this test:\n  check Engine::wait_in_line", said)

    def test_a_call_that_moved_with_its_code_keeps_its_line_under_the_new_name(self):
        areas = [SMALL[0], ("Checks", "check check_parts"), SMALL[2]]
        code = "use super::*;\nimpl Engine { fn new(&self) { self.wait_in_line(); } }"
        said = wrong_in({**FILES, "check_parts": code}, ["check Engine::wait_in_line"], areas)
        self.assertIn("check Engine::wait_in_line  ->  check_parts Engine::wait_in_line", said)
        self.assertNotIn("Do not add a line", said)
        self.assertNotIn("Delete their lines", said)
        # From another area it is a new call, and so is a second one where one line is gone.
        said = wrong_in({**FILES, "words": code}, ["check Engine::wait_in_line"], SMALL)
        self.assertIn("words.rs (Base) calls Engine::wait_in_line", said)
        self.assertIn("Delete their lines", said)
        areas[1] = ("Checks", "check check_more check_parts")
        said = wrong_in({**FILES, "check_more": code, "check_parts": code}, ["check Engine::wait_in_line"], areas)
        self.assertIn("->  check_more Engine::wait_in_line", said)
        self.assertIn("check_parts.rs (Checks) calls Engine::wait_in_line", said)

    def test_a_call_of_a_function_that_moved_keeps_its_line_under_the_new_name(self):
        sources = {**FILES, "check": FILES["check"] + "fn f() { turn::cut(\"\"); }"}
        said = wrong_in(sources, ["check queue::cut"], SMALL)
        self.assertIn("check queue::cut  ->  check turn::cut", said)
        self.assertNotIn("Do not add a line", said)
        self.assertNotIn("Delete their lines", said)
        for other in ("check queue::cut_off", "words queue::cut", "check Engine::cut"):
            said = wrong_in(sources, [other], SMALL)
            self.assertIn("check.rs (Checks) calls turn::cut", said)
            self.assertIn("Delete their lines", said)

    def test_a_file_without_an_area_is_named_and_so_is_an_area_without_its_file(self):
        said = wrong_in({**FILES, "brand_new": "//! What it does.\n\nfn a() {}\n//! Area: Checks.\n"}, [], SMALL)
        self.assertIn("brand_new.rs has no area: say the one", said)
        self.assertIn("turn/more", places_of({**FILES, "turn/more": ""}, SMALL)[0])
        self.assertIn("words is in AREAS and not in the engine's folder",
                      wrong_in({f: t for f, t in FILES.items() if f != "words"}, [], SMALL))
        twice = [*SMALL[:2], ("Turns", "queue turn/ check")]
        self.assertIn("check is in two areas: Checks and Turns", wrong_in(FILES, [], twice))

    def test_a_file_says_its_area_itself(self):
        new = {"brand_new": "//! What it does.\n//!\n//! Area: Checks.\n\nuse super::*;\nfn a() {}\n",
               "more/mod": "//! Area: Turns\n", "more/one": "//! One of them.\n"}
        places, wrong = places_of({**FILES, **new}, SMALL)
        self.assertEqual((places["brand_new"], places["more/mod"], places["more/one"], wrong), (1, 2, 2, []))
        up = wrong_in({**FILES, **new, "brand_new": new["brand_new"] + "fn f() { turn::cut(\"\"); }"}, [], SMALL)
        self.assertIn("brand_new.rs (Checks) calls turn::cut, which is in turn/mod.rs (Turns)", up)
        self.assertIn("there is none of that name: Base, Checks, Turns",
                      wrong_in({**FILES, "brand_new": "//! Area: Cheques.\n"}, [], SMALL))
        self.assertIn("seems to say its area", wrong_in({**FILES, "turn/new": "//! area: Base.\n"}, [], SMALL))
        deep = {"turn/sub/mod": "//! Area: Base.\n", "turn/sub/one": "", "turn/other/one": ""}
        places, wrong = places_of({**FILES, **deep}, SMALL)
        self.assertEqual(([places[f] for f in deep], wrong), ([0, 0, 2], []))
        self.assertIn("take check out of AREAS",
                      wrong_in({**FILES, "check": "//! Area: Checks.\n" + FILES["check"]}, [], SMALL))

    def test_each_way_to_call_is_seen(self):
        for code in ("fn f() { turn::cut(\"\"); }", "fn f() { super::turn::cut(\"\"); }",
                     "fn f() { crate::engine::turn::cut(\"\"); }", "use super::turn::cut;\nfn f() { cut(\"\"); }",
                     "use super::turn::{begin, cut as short};\nfn f() { short(\"\"); }",
                     "fn f(t: Option<&str>) { t.map(turn::cut); }",
                     "fn f() { use super::turn::cut; Some(\"\").map(cut); }",
                     "fn f() { json!({\"a\": turn::cut(\"\")}); }"):
            self.assertEqual(self.up_from_check(code), ["check turn::cut"], code)
        for code in ("fn f(e: &Arc<Engine>) { e.go(); }", "fn f(e: &Engine) { Engine::go(e); }",
                     "impl Engine { fn f(self: &Arc<Self>) { let me = Arc::clone(self); run(move || me.go()); } }",
                     "fn f(l: queue::Lines) { let e = Arc::new(Engine { lines: l }); e.go(); }"):
            self.assertEqual(self.up_from_check(code), ["check Engine::go"], code)

    def test_code_after_something_marked_for_tests_is_still_read(self):
        call = "impl Engine { fn f(&self) { self.wait_in_line(); } }"
        for code in ("struct A { a: i64, #[cfg(test)] b: Mutex<&'static str>, }\n",
                     "struct A { #[cfg(test)] b: (i64, i64) }\n", "#[cfg(test)]\nuse super::turn::cut;\n",
                     "fn g() { #[cfg(test)] if a { turn::cut(\"\"); } }\n",
                     "#[cfg(test)]\npub(super) fn g<A, B>(a: A) { turn::cut(\"\"); }\n"):
            self.assertEqual(self.up_from_check(code + call), ["check Engine::wait_in_line"], code)

    def test_two_methods_with_one_name_are_not_mixed_up(self):
        self.assertEqual(self.up_from_check("fn f(e: &Engine) { e.lines.go(); }"), ["check queue::Lines::go"])
        self.assertEqual(self.up_from_check("fn f(l: &queue::Lines, e: &Engine) { l.go(); e.go(); }"),
                         ["check Engine::go", "check queue::Lines::go"])
        self.assertEqual(self.up_from_check("fn f(all: Vec<i64>) { all.len(); }"), [])

    def test_an_everyday_name_on_a_higher_type_is_not_guessed(self):
        queue = FILES["queue"] + "impl Lines { pub fn join(&self) {} }\n"
        code = "fn f(a: &A) { let names = a.iter().collect::<Vec<_>>(); names.join(\", \"); }\n" \
               "fn g(l: &queue::Lines) { l.join(); }\n"
        for calls, up in ((code.split("\n")[0], []), (code, ["check queue::Lines::join"])):
            sources = {**FILES, "queue": queue, "check": FILES["check"] + calls}
            self.assertEqual(sorted(calls_up(sources, places_of(sources, SMALL)[0])), up)

    def test_a_value_another_crates_type_makes_is_not_taken_for_the_engine(self):
        for code, up in (("fn f() { let mut h = Hasher::new(); h.wait_in_line(); }", []),
                         ("fn f(e: Engine) { let a = Arc::new(e); a.wait_in_line(); }",
                          ["check Engine::wait_in_line"])):
            self.assertEqual(self.up_from_check(code), up, code)

    def test_what_is_no_call_up_is_not_taken_for_one(self):
        for code in ("#[cfg(test)]\nmod tests { fn f() { super::turn::cut(\"\"); } }", "// turn::cut(a)\n",
                     "fn f() { let s = \"turn::cut(a)\"; }", "use super::turn::cut;\nfn f(cut: i64) { g(cut); }",
                     "use other::turn;\nfn f() { turn::cut(\"\"); }", "fn f() { words::clip(\"\"); }"):
            self.assertEqual(self.up_from_check(code), [], code)


if __name__ == "__main__":
    unittest.main()
