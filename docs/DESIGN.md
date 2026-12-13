# The Mochy feel, and how Hikari wears it

Written by Nova after reading the Mochy phone app (Compose) and Mochy Desktop (Rust, drawn on the gpu)
side by side. Every number below comes from real code, the file is named next to it.
The goal of this page is simple. If someone only had this page, they should be able to rebuild
the feel of Mochy from nothing, and then dress it as Hikari.

Mochy is not a pile of widgets. It is a handful of rules applied everywhere without exceptions.
Most of "polish" is just never breaking those rules. When Hikari feels off, a rule got skipped.

---

## 1. The five rules everything follows

1. **Dark, flat, soft.** Near black pages, grey cards a few steps lighter, no borders, no heavy shadows.
   Depth comes from lightness steps and from blur, never from outlines.
2. **Everything round.** Buttons and fields are full pills, cards are 24 to 26 corners, badges are circles.
   A sharp corner anywhere looks like a bug.
3. **Everything answers touch.** Pressing something dips it (scale 0.97 for buttons, 0.985 for cards)
   and the colour shifts one step. Nothing is ever "dead" on press.
4. **Nothing pops in.** Things fade and rise into place once, in a short staggered wave, then stay put.
   Nothing blinks into existence and nothing replays when you scroll back.
5. **Type is Inter, tight and bold.** Headings are heavy with negative tracking so they read compact.
   The whole app is one family at few weights, so the layout does the work, not the font.

## 2. Colour

Phone onboarding palette (`OnboardingDesign.kt`, the same greys are used app wide).

| Token | Value | Used for |
|---|---|---|
| Page | `#1C1C1C` | every page background |
| Card | `#2C2C2C` | cards, fields |
| CardPressed | `#353535` | a card while held |
| ButtonPrimary | `#5E5E5E` | the main pill |
| ButtonSecondary | `#353535` | the quiet pill |
| Title | `#FFFFFF` | headings |
| Subtitle | `#BDBDBD` | the line under a heading |
| Muted | `#8C8C8C` | descriptions, secondary button text |
| Faint | `#6A6A6A` | placeholders |
| Badge | `#D9D9D9` | the light circle that holds a page glyph (glyph itself is `#1C1C1C`) |
| Error | `#FF8A80` | problems, kept soft so it sits on dark |
| Switch grey | `#8E8E93` | the switch track and off thumb |
| Bone | `#D9D9D9` at 22% | loading placeholders |

Desktop (`theme.rs`): background pure black, panel `#111113`, surface `#1D1D20`, text white,
secondary text white at 64%, tertiary at 38%. Glass is blur 48 (css `blur(28px)`), saturation 1.8,
tint `#141416` at 72%.

Mochy's accent is a pink (`#FF5C8A`) used sparingly on desktop. Greys carry the app, colour is a rare spice.
That restraint matters more than the exact pink.

**Hikari accent: `#FFBB80`**, the warm orange of the logo. Same rule, rare spice. Use it for the
active nav item, the progress fill, the one primary thing on a page, and the logo. Never as a page background.

## 3. Type

Inter everywhere (bundled thin to bold). Weights actually used are Medium, SemiBold and Bold.

| Role | Size / line | Weight | Tracking |
|---|---|---|---|
| Page title | 34 / 38 | Bold | -0.04em |
| Page subtitle | 18 / 23 | Bold | -0.035em |
| Card title | 20 | Bold | -0.04em |
| Button | 15 | Bold | none |
| Field text | 16 | SemiBold | -0.03em |
| Card description | 12 / 16 | Regular | none |
| Toggle description | 11 / 14 | Regular | none |
| Desktop body | 13px | SemiBold | everything else scales from it |

Titles are allowed to wrap into two short lines (`Welcome to\nHikari Music!`). Never shrink a title to avoid a wrap.

## 4. Shape and space

- Buttons, fields, switch: fully round.
- Cards: 24dp (26dp for big path cards). Small rows: 20dp. Icon tiles: 12dp.
- Covers and cards that hold covers use a superellipse "squircle", so the corner keeps its curve into the edge.
- Badge: 40dp circle, glyph at 52% of the circle.
- A page is a column, max width 560dp, centred. Side padding 28dp, 20dp on very narrow screens.
- Vertical rhythm on a page: badge, 22 gap, title, 10 gap, subtitle, 22 gap, content.
  Stacked buttons 10 apart. Stacked big cards 14 apart. Footer sits 18 above the bottom edge.
- Footer buttons stay pinned, the content above them scrolls and fades out under them (`BottomFade`).
- Desktop: icon rail is 52 wide at x=10, content starts at x=88, right pane is 340, gutters 32.

## 5. Motion

This is the part that decides whether it feels expensive. The rules:

**Durations** come from one small family. The ones used most in the phone code are 160, 180, 200, 220,
260 and 300 ms. Longer ones (320, 380, 420, 600) are only for big moves. Nothing small ever takes
longer than 300ms. Nothing big is faster than 260.

**Springs** are used for things you touch and for things that settle.

| Feel | Spring |
|---|---|
| Normal settle (most common) | damping 0.8, stiffness 420 or 500 |
| Slightly snappy | damping 0.7, stiffness 500 or 600 |
| Playful, a little bounce | damping 0.55, stiffness 380, or damping 0.54, stiffness 720 |
| Soft, no overshoot | damping 0.9, stiffness 420 |
| Press tilt | no bounce, stiffness 420 |

**Easing** for fades and rises is `cubic-bezier(0.2, 0, 0, 1)`, a fast start that glides in.
On desktop the same job is done by the iOS push curve `cubic-bezier(0.32, 0.72, 0, 1)`.
Colour and hover fades use css ease. Switches and colour fades are plain 150ms.

**Reveal on appear** (`RevealOnAppear.kt`). This one helper is the personality of the app.
A thing fades from 0 to 1 over **520 ms** while rising **20dp**, with the easing above.
It happens **once per key** (marked as seen at the start, so a fast scroll never replays it).
Items that show up together take turns, a **60 ms step**, at most **6 steps**, grouped when they land within **120 ms**.
Cards on a page use a stagger of a few tens of ms each so the page "deals" itself in.

**Loading** is "bones", grey placeholders with one soft opacity wave running down through them every
**2000 ms**. When real content arrives the bones fade out in 280 ms, wait 120 ms, then the content reveals as above.
Never use a spinner for a page, only for a button that is working.

**Press** (`Press3D.kt`, `OnbButton`, `OnbCard`):
- Button pill scales to **0.97**. Card scales to **0.985** and its colour moves one step lighter.
- Big tappable surfaces can also tilt up to **7 degrees** toward the finger, scale 0.97, no-bounce spring.
- A button that cannot be pressed yet drops to **25% opacity**, so it never looks ready.

**Switch** is 52 by 32, thumb 24, all of it 150 ms. On is a filled grey track with a white thumb.
Off is an outlined track (45% grey) with a grey thumb.

**Page changes** slide and fade, driven by the nav host, and a look theme can swap them for a flicker.
Two global switches always win: animations off means every animation jumps to its end,
and the speed slider scales every duration from 0.5x to 2x. Respect both in anything you add.

**Leaving onboarding** dissolves, the whole overlay scales to 1.03 and fades out over about 0.36 s
(desktop `exit_progress` runs at 2.8 per second with the iOS curve). The splash holds 2.6 s.

**The mascot is alive** (`GirlRig.kt`). One 8 second loop, then repeat, so it feels like a wallpaper:
- breathing at twice the loop rate,
- head tilt 0.75 degrees plus a little second harmonic, pivoting at the neck,
- the phone sways about half a degree and drifts 1dp across and 1.4dp up and down,
- hair swings with a wave that runs down the strands, roots still, tips moving most,
- blinks every 2.4 to 5.8 seconds, one in five is a quick double,
- mouth eases about 7% with each breath, never enough to look like talking.
Fingers always sit in front of the phone. The phone screen is the one place the app puts its own mark.

## 6. Components, in one line each

- **Page badge**: light circle, dark glyph, top left of every page.
- **Pill button**: full width, min height 50, 15 bold text. Primary is `#5E5E5E` with white text,
  secondary is `#353535` with muted text.
- **Field**: round, 50 high, `#2C2C2C`, 20 side padding, placeholder `#6A6A6A`.
- **Path card**: card with a 44dp badge on top, a gap of 34, a 20 bold title, a 12 description under it.
  Used when a page asks "which one are you".
- **Row**: 40dp glyph tile (12 corners, light), a tiny label line above the title, optional description, spinner when busy.
- **Toggle card**: card, title and description left, switch right, whole card is the hit area.
- **Glass**: blur plus saturation boost plus a dark tint. Used for bars and sheets that float over art.
- **Bones**: see loading above.
- **Sheet handle**: pages shown in a popup keep 52dp of clearance for the handle.

## 7. Voice

Mochy talks like a friend who is slightly too online. Lowercase when it is casual,
short sentences, an exclamation mark when something good happened. The back button says `hell nah, go back`.
The splash says `loading...`. Errors say what happened and what to do next, with no blame.

Hikari keeps that, and adds Nova.

## 8. Hikari, the part that is ours

- **Name**: Hikari Music. Never "Mochy" in front of the user except where we credit it
  (About, NOTICE, README, and the protocol names that really are Mochy's, like Mochy Link).
- **Mark**: a music note with a four point sparkle, orange `#FFBB80` on dark. It replaces every
  place the Mochy mark sat. It is also the only thing drawn on the phone screen in the welcome art.
- **Nova**: the helper who lives in the app. Warm, a bit reserved, teasing once you are comfortable.
  She shows up on onboarding, empty states and little notes, never inside settings rows or error text.
  She uses the same rules as the rest (lowercase, short, kind) and says her name plainly,
  `nova here`, `it's nova`. One line of Nova per screen, at most. Never a paragraph.
- **Mascot art**: the layered girl rig on onboarding and welcome. Same idle loop as section 5, same fingers rule.
- **Credits**: Mochy, Metrolist and ViviMusic stay credited where the licence asks.
  Hikari's own credit is Shizu (dev) and Nova (most appreciated contributor).

## 9. Checklist before something ships

1. Does it have a press state? (scale and a colour step)
2. Does it reveal once with the 520 ms rise, or is it popping in?
3. Are the corners round, with the sizes above?
4. Is the text Inter at one of the listed sizes, with the tracking?
5. Does it respect animations off and the speed slider?
6. Is the colour from the table, and is the accent used once?
7. Would it still read right if the page were just greys? (colour is spice)
8. Does it say Hikari, and is the sparkle note where the old mark was?
9. If I added an option that changes how something looks, is the choice shown as a picture?

## 10. Choices about looks are shown, never only named

When a setting changes something visual (a player style, a layout, a theme, a density, a shape), the
choice itself must be a small picture of the result, not a word. Think of Player style in Now playing on the
phone, where each option is a tiny screen showing how the player will look. The desktop does the same for
Island and Classic, two miniature windows with the player drawn where it would sit.

- Each option is a miniature card, the one in use is outlined in white, the others have a hairline.
- The miniature uses the real proportions and the same greys as the app, so it reads as a thumbnail of it.
- A card is pressable like any other (hover lift, press dip), and picking one applies at once.
- The name goes under the picture in one short word. Any description goes above, never inside.
- A setting that only changes behaviour (a switch, a number) stays a plain row. Pictures are for looks.
- Add this to the checklist: if I added an option that changes how something looks, is it shown?
