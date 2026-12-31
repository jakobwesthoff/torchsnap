# GPUI Kit instead of our own UI components

GPUI Kit is a library of ready-made UI components for GPUI, the framework
Torchsnap draws its windows with. Torchsnap has a component library of its own,
`torchsnap-ui`. This document answers whether moving to the Kit would pay off,
above all whether we would have less code to maintain.

**Verdict: we stay with our own components and copy single patterns from the Kit
where one solves a problem we have.** A move would save between 1 and 7 % of our
UI code, depending on how much of our look we give up. The launcher's search
field can't move as things are, because the Kit's text field lacks two things it
needs. Section 8 lists what would change this verdict. Read it first when the
question comes up again.

Researched on 2026-12-31, Torchsnap `5a4f3c52c` against GPUI Kit 1.2.0. Three
reviewers answered the same questions independently and without knowing what we
had decided before, and all three came to this verdict. Statements marked
_(estimate)_ come from reading the code, as nobody ported a component to this
version. _(not tried)_ marks what follows from the code but was never run. Paths
that start with `kit:` are in the Kit's repository [1], below `crates/`.

## 1. What GPUI Kit is

The Kit comes from Longbridge, a company that builds its own trading app with
it. It was called `gpui-component` before. Three of its crates matter here:

| Crate | What it holds |
|---|---|
| `gpui-base` | The behaviour of components without a look: text field, select, popover, dialog, scrollbar, text selection |
| `gpui-component` | More than 60 styled components on top of it, with a theme |
| `gpui-kit` | One crate that passes on GPUI, both of the above and icons |

Its licence is Apache-2.0, which our rules allow.

The project is large and busy. Version 1.0.0 is from 2026-12-14 and 1.2.0 from
2026-12-28. Since September it has had about one release a week, and more than
800 pull requests were merged in December alone. Since 1.0 it promises that code
written against its own 1.x API keeps compiling. The GPUI it passes on is
excluded, behaviour may still change, and so may the exact pixels of its styles
[2]. The notes of 1.2.0 list 35 such changes, among them what has the focus in a
dialog and which keys reach the surrounding view [3].

### The GPUI underneath

The Kit used to build on a copy of GPUI that its authors published under another
name. Since 1.0 it builds on the official release. It asks for exactly 0.3.0,
the version Torchsnap uses, so both share one GPUI.

Two ties remain:

- The version is pinned exactly (`gpui = "=0.3.0"`). With the Kit in our build,
  we can take a new GPUI only after the Kit has taken it.
- The macros still come from the authors' own copy, `gpui-pre-macros`. That adds
  a crate to the build, but no second GPUI.

### A project with nearly the same name

`gpuikit` by iamnbutler [4] is a different library. It builds on
`gpui-unofficial`, whose types don't match those of the official GPUI, and it
announces breaking changes for every release. It is no option for us.

## 2. What it could replace

`torchsnap-ui` has about 17,000 lines of production code, and `torchsnap-app`,
which builds the windows from it, about 29,000. Comments, blank lines and test
code are not counted here or below.

Roughly 7,100 of the 17,000 lines have a counterpart in the Kit. That is the
upper limit, before anything is subtracted that has to stay:

| Ours | Lines | Counterpart in the Kit | What stands in the way |
|---|---:|---|---|
| Text field | 1,503 | `Input` | Two missing features, see below |
| Virtual list and columns | 633 | `VirtualList`, `DataTable` | The Kit's list must know the height of each row in advance (`kit:base/src/virtual_list.rs`). Ours measures rows as they appear. `MessageScroller` does that too, but is made for chats and only in the styled crate |
| Select | 549 | `Select`, `Combobox` | With `gpui-base`, the list, the highlight and scrolling stay ours |
| Sidebar, window frame | 902 | `Sidebar`, `TitleBar` | Only in the styled crate, with another look |
| Markdown | 468 | `TextView` | It loads images from the text. Ours drops them, so that a gadget's text can't make the app fetch something |
| Scrollbar | 416 | `Scrollbar` | An adapter for the launcher's list |
| Slider | 335 | `Slider` | Little |
| Modal | 305 | `Dialog` | Keeping Tab inside the dialog needs the Kit's root view in the window |
| Popover | 303 | `Popover` | Little |
| Buttons, switches, badges and other small parts | about 1,700 | the same names | Most of the code is the look, which stays ours with `gpui-base` |

The other 9,900 lines have no counterpart. The biggest part draws the views of
gadgets. A gadget sends its view as data, and our renderer turns it into
elements. The rest covers, among others, shortcuts and their recorder, the rules
for untrusted SVG files, and the hint bar.

### Why the search field can't move

The launcher keeps the focus in the search field while the arrow keys move
through the results. Two things our field does for this are missing in the
Kit's:

- **It tells a screen reader which result is selected.** The field carries an
  extra node for the selected result and names it as its active descendant
  (`crates/torchsnap-ui/src/text/text_field.rs`). GPUI's own function for this
  works only for elements inside the focused one, and the results are beside the
  field. The Kit's text field offers no way to add such a node. Without it, a
  screen reader has nothing that names the selected result _(not tried)_.
- **It shows a preview in place of the query** and turns it into the field's
  text on the first edit. The Kit has inline suggestions, but only in its code
  editor (`kit:base/src/input/base/kind.rs`).

So the largest single part we could hand over stays with us, whatever else
moves.

## 3. How much less code we would maintain

| Way | Fewer lines of production code _(estimate)_ | Share of our UI code |
|---|---:|---:|
| `gpui-base` with our own look | 500 to 2,100 | 1 to 5 % |
| Styled components with their look | 1,200 to 3,100 | 3 to 7 % |
| The text field on top, once it can move | about 1,100 more | 2 % |

The reviewers' estimates differ mainly in how much of a component is look. One
of them goes up to 4,700 lines for moving everything, including the text field
and the Markdown view. The table leaves those two out, as they can't move as
they are, and the author of that estimate expects its lower end. The number of
test lines that could go is even less certain. The reviewers expect between
1,500 and 6,500 of about 29,700 lines, as most tests describe what a user gets,
and a wrapper around a Kit component has to keep the same promises.

Fewer lines of ours don't mean less code to understand. When something breaks,
we have to read the code that does the work, whoever wrote it:

| Part | Ours | The Kit's |
|---|---:|---:|
| Text field | 1,503 | about 28,000, including a code editor |
| Scrollbar | 416 | about 1,700 |
| Slider | 335 | about 950 |

Ours are small because they do only what Torchsnap needs. We would own a little
less code and would have to understand much more.

## 4. What we would gain

Fewer lines are not the only argument for the Kit. This is what it does better
or in addition:

| Gain | What it is worth to us |
|---|---|
| Many people find and fix bugs, above all in input methods and accessibility | The strongest point, see section 7 |
| Selectable text in release notes, errors and gadget views | The most visible gain. Release notes and errors have a copy button today |
| A screen reader can set the text and the cursor of a field | Useful. We can add it to our own field |
| Typing the first letters of an entry in an open select | Nice to have and small to build |
| Tables, charts, a code editor, a date picker | No use for them today |

The reviewers found nothing that Torchsnap needs today and only the Kit has.

## 5. What it would cost

**Packages.** Measured on `3fc789bbd` with the Kit added to `torchsnap-ui`:

| | macOS | Linux |
|---|---:|---:|
| Packages the app is built from today | 485 | 631 |
| Added by `gpui-base` | 37 | 20 |
| Added by `gpui-component` | 74 | 57 |

Build scripts and test tools are not counted. Every added package has a
permissive licence, and none is under the GPL or a similar one. `gpui-base`
can't be taken in parts: a Markdown parser, an HTML parser and types for code
editors come along, and its text storage is an exactly pinned beta (`ropey`
2.0.0-beta.1).

**Program size.** We built a small test window on Linux in release mode. With
plain GPUI and two pieces of text, the program has 12.7 MB. With the text field
and button of `gpui-component` in their place, it has 24.1 MB. That is about
11.5 MB more, the same as in our trial of November (section 9).

**Updates.** We could stay on one version of the Kit and update when we need to,
but each update can change behaviour. A compiler doesn't notice when a key goes
somewhere else, and in a launcher that is operated by keyboard, those are the
changes that matter.

**The look.** The styled components have their own theme, sizes and focus rings.
Gadget views are drawn by our renderer, so both would have to be kept alike. The
repository holds 910 reference pictures, and each control that looks different
needs new ones on macOS and Linux.

**The root view.** Dialogs, tooltips and notifications of the styled crate need
the Kit's `Root` as the outermost view of a window. It paints an opaque
background and adds a window border (`kit:component/src/root.rs`). The
launcher's window is transparent and draws its own frame, so the two would clash
_(not tried)_. `gpui-base` paints neither. Only its dialogs need a root view, to
keep Tab inside.

**One company behind it.** Two people made nearly 60 % of the Kit's commits, and
one account owns its crates on crates.io. The project is healthy, but a trading
app decides where it goes. The first things the notes of 1.2.0 name are a code
editor and new charts.

## 6. Ways to do it

| Way | Gain | Risk | Assessment |
|---|---|---|---|
| Move everything | The most lines | High: launcher, look, all pictures | No |
| Take single styled components | Few lines each | Two looks side by side, and the whole library for a small part | No |
| Build on `gpui-base`, one component at a time | 500 to 2,100 lines | Bound to the Kit's GPUI version and releases | Not today, but the only move worth another look |
| Copy single patterns | Better behaviour, no fewer lines | Low | **Yes**, as we already do for the column handle |

A copied pattern gets a note in `THIRD-PARTY-NOTICES`. Good candidates are
setting text and cursor through a screen reader, and selectable text if users
ask for it.

> [!TIP]
> A trial of one or two days would test the estimate for `gpui-base`. Rebuild
> the popover and the select on it in a throwaway branch, run their existing
> tests and count the lines before and after. If that saves fewer than 150
> lines, the estimate is too high and `gpui-base` is off the table.

## 7. The strongest argument for the move

Text input is never finished. Input methods, writing directions and screen
readers bring cases that one developer doesn't meet, and our text field is
maintained by one person. More than 200 people contributed to the Kit in the
last three months, and its text field gets fixes all the time. GPUI is also
still at 0.x, so each of its releases can mean work on our 17,000 lines that the
Kit's team would otherwise do for its part.

We still stay, for two reasons. The part this argument is about, the search
field, is the one that can't move. And neither the reviewers nor our todos name
a bug in the editing of our field that the Kit has already solved.

## 8. When to look at this again

The verdict changes when one of these happens:

- The Kit's text field can announce an entry outside itself and show a preview.
  Both could be proposed to the project. Then a trial with the text field on
  `gpui-base` is worth it.
- Torchsnap or the gadget API needs a large component we don't have, such as a
  text field with several lines, a table or selectable text across a window.
- Bugs in our text field or our scrolling keep coming back.
- The Kit follows the next GPUI releases within days, as it did with 0.3.0, and
  keeps its keyboard behaviour stable for about half a year.

## 9. Compared with November

We looked at the Kit twice in November 2026. On the 15th we ported a few
components to version 0.8.1 as a trial, and on the 24th we reviewed version
0.11.0. We decided against it (ADR 33). These were the reasons:

| Reason in November | Today |
|---|---|
| The Kit needs an unofficial copy of GPUI | Gone, apart from the macros |
| Its version pins move forward every week | It pins an official release, but still exactly |
| No component replaces one of ours as it is | Still true |
| Dialogs and tooltips need the Kit's root view | Still true for the styled crate |
| A move saves 2,000 to 2,500 lines, the text field included | 500 to 2,100 with `gpui-base`, about 1,100 more if the text field could move |
| The trial needed about 5 MB more memory | Not measured again |

The trial also moved the search input to the Kit. Our part shrank from 1,109 to
about 240 lines, but keys had to be bound again, pasting needed a hook, and the
placeholder's colour could not be matched. The review does not mention the two
gaps of section 2.

The decision in ADR 33 stays as it is.

## 10. Not checked

- No component was ported to 1.2.0, so all savings are estimates.
- Start time and memory were not measured.
- Nobody tried the Kit with VoiceOver or Orca. That its text field can't
  announce a result comes from its code. Whether VoiceOver reads our own
  announcement still has to be checked, too
  (`01M7H1V4WEHCZ8FVYWXDX45Y3F-check-that-voiceover-announces-the-launcher-selection.md`).
- The Kit's `Root` was not tried in the launcher's window.
- We did not compare how the Kit's and our components feel in use.

## Sources

- [1] <https://github.com/longbridge/gpui-kit>, tag `v1.2.0`
- [2] <https://github.com/longbridge/gpui-kit/blob/v1.2.0/CONTRIBUTING.md>, "API
  Compatibility"
- [3] <https://github.com/longbridge/gpui-kit/releases/tag/v1.2.0>, "Upgrading
  from 1.1"
- [4] <https://github.com/iamnbutler/gpuikit>
- Release dates and versions: crates.io. Pull requests and contributors: the
  GitHub API, both read on 2026-12-31.
