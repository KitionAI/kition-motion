# Changelog

## Unreleased

## 0.2.2027010117

- A background render of the queue that finishes while the engine polls it keeps how its last item ended. The
  engine's notice at the end of such a render counts each item whose render failed, not only the last ones, and
  says so when the render was stopped as well.
- Splitting an export in the Render Queue keeps the audio before the first output frame.
  Render workers now receive each file's frame range. Segment size estimates use the full
  frame duration below 1 fps and the selected channel count and sample width for WAV and AIFF.

## 0.2.2026123007

- Collect Files that stops part-way says what it had written by then: up to five files by name, and
  how many more there were.
- The descriptions of `edit.delete`, `edit.cut`, `edit.liftWorkArea`, `edit.extractWorkArea` and
  `project.delete` say that a layer whose parent goes is compensated for that parent's transform and
  loses the movement it inherits from it.
- `motion_check` reports compositions of one name and footage items of one name
  (`motion.same-name`, at most 100 of them): an expression that names them gets the first.
- An output preset saved with a height alone renders at that height, and so does a new job of the render queue;
  both rendered at the composition's size. Saving a preset with an output file or an action after the render,
  which are the job's own, is refused; they were left out.

## 0.2.2026122913

- Changes since 0.2.2026122801.

## 0.2.2026122821

- Moving or transforming keyframes keeps edits that arrive during the drag.
  Keys you drag past reappear even if an agent or the host moves another key.
  If the same key changed, the editor asks you to start the drag again.

- Pressing Render immediately after changing an output now writes to the saved name and folder.
  The queue could use the previous destination and write a sequence under a single file name.
  Output patterns now use the project and composition names at the start of the render. A slash in
  the composition name no longer adds a folder. A movie can have a number sign in its name, and an
  image sequence without a frame number in its pattern still returns every frame. Frames arrive in
  order even when the number grows beyond the digits in the pattern. Exporting or stopping a job
  keeps Content-Aware Fill frames intact, and a still left over from an earlier export can no
  longer replace a frame of the same name. When Save Frame As or Collect Files writes
  to a name a render used, the host receives the latest file once. You can also stop a job while the
  queue starts, receives the last frame or saves files. A write already sent to the host may
  finish. The stopped job shows what was written and sends no further frames. If a later
  frame fails to save, the row keeps the first saved path and file count alongside the error.

- Mask paths use their own composition's playhead and frame rate. Mask interpolation
  counts only new keys, even when two segments share an endpoint.
- Graph handles show and edit the right speed as soon as you stretch or reverse
  a layer, even if the selection stays the same.
- Paste reports how many keys it placed. A background paste keeps the viewer's
  selection. Locked layers keep their keys when an agent sends a new keyframe list.
- After Undo or a jump in History, new objects get fresh ids. Returning to an earlier branch
  keeps the ids of the objects there.
- Going back one step in History stops at an edit even if someone has since
  deleted the key it added or the layer it changed. This includes a merged
  edit that returned another property to its original value.
- Collect Files keeps links to missing files above the project pointing to the same place,
  even through a symbolic link. It reserves missing names in (Footage) regardless of case.
- For a 2D layer set to Orient Along Path, a parent change stops if it cannot
  keep the layer's angle both while moving and at rest.
- When a parent stretches the axes differently, Position speeds and roving key times
  follow the new length of each part of the path. Selected keys stay selected when
  a parent change or a paste moves them. Background edits keep the same roving
  key selected even if another key takes its old time.
- Changing parents now names the layer and stops before editing if an expression controls Position
  or a 3D layer uses Auto-Orient along a motion path.
- A 2D layer keeps its position when it gets or leaves a 3D parent. Cameras and lights
  keep their position and aim. If the new axes cannot preserve an animated aim, the change stops first.
- Pressing Enter as you release the expression pick whip now keeps text typed after the link.
  Escape after release discards that text. While editing, Escape before release cancels the drag and
  discards the draft. In both cases focus leaves the field and the next edit can be committed normally.
  Escape also cancels a drag started directly on the handle without changing a draft in another field.
  Removing the source during a drag clears the target highlight.
  If an effect moves while the link is being made, the edit follows it. Removing the effect or
  changing its expression leaves the other effects and the newer text untouched.
  Moving an effect while you type keeps the draft and text selection with it, even if the
  destination group was closed. Enter saves the draft and Escape restores the latest expression.

- A nested composition is silent before its start and from its new end after shortening it, even with
  Time Stretch or Time Remap. Layers crossing either end could still be heard in the longer composition.
  A brief turn back inside the composition stays audible even when two Time Remap readings coincide.
  An expression that keeps the keyed value now preserves both turns and jumps across the boundary.
  On an eased Time Remap with an expression, the sound also ends exactly at the boundary.
- In a project that others edit too, a step another app sends is refused when the project changed since the app
  read it. That was dropped on the way to the engine.
- A layer copied with the one its effect reads (a map, a matte) reads the copy of that layer, in another composition
  too. The copy read the original, or a layer of the other composition.
- Copy with a text animator selected says that it cannot be copied by itself. It copied the whole layer.
- A duplicated composition's effects read its own layers. They read nothing.
- A comment on a composition named with the number of another one is refused with both ids.

## 0.2.2026122801

- The comment commands are the ones of every kit: `comment.add` and `comment.reply` answer `{id}`, the id of the
  thread or of the comment; `comment.edit` and `comment.delete` take the comment's own id (`comment:…`), the
  latter also a thread's, to delete it whole. A comment holds its thread while it is written, whichever of its
  comments the command names.
- A comment another person wrote in a project edited live is something to save. A place an agent names wrongly is
  refused with the id it gave, `layer:5` or `comp:2`.
- A project file changed by another program is read again with its comments: a reply saved there is there, and a thread
  deleted there is gone. The next save wrote the comments the project had before over them.
- A comment's place takes its point in the one form every kit has, `{x, y}`.
- An agent's reply to a comment thread, or its edit, move, resolve or delete of one, holds the thread while it is
  written, as a person's does. The engine said it needs nothing held.
- A refused preview names a composition's layers by the ids an agent gives, `layer:5`, and a project
  item `item:3`. It gave their bare numbers.
- A person's drag stays one undo step when an agent reads or changes the project in the middle of it. Every call of
  the agent's cut the drag in two. While the project is edited live that holds whatever the server has accepted of the
  drag, and also when a colleague deletes what the agent changed in the meantime. An Undo of it takes nothing of the
  step before it.
- A comment that an Undo, a Redo, a draft or a restored version brings back is something to save. It was lost when the
  project closed.
- An Undo that cannot be made while the project is edited live says why and changes nothing. It could take back a part
  of a drag, and the drag was gone from the history.
- A change a project cannot hold is refused with the reason while the project is edited live, and changes nothing. An
  agent's Undo after one took back what the person had done since the agent's step. In a project open here alone such
  an Undo is refused.
- A project that was saved empty has nothing unsaved once an edit is undone, while it is edited live. It stayed marked
  as unsaved.
- Collect Files into a folder that has files of the same names points the copy of the project at the names its own
  files were written under. It pointed at the files that were there before. A file missing in the project's own
  `(Footage)` stays missing in the copy; a readable file of its name stood for both. The collecting is refused when the
  folder leaves a copy no other name than that.
- Going to an earlier state in the history (`edit.history.goto`) keeps what others have changed since, as Undo does. A
  state of another branch from before their change is refused, for it would take the change back, and so is every other
  branch while the project is edited live; the refusal names the state the branch begins at. A way that is refused half
  way says how many of its steps were taken. Undo along a branch gone to is refused in the same way, and a file read
  again that is the same as before leaves every state one to go to.
- The items of the project are taken by a name only when one of them has it: `layer.addItem`, `project.rename`,
  `project.delete`, the proxies, Metadata and a comment's composition refuse a name that several have, with their ids.
  The first of them was taken.
- Copy and Cut with a mask selected take the mask, and Paste puts it onto the selected layers. The whole layer was
  copied, so pasting a cut mask made a second layer. Cut is refused for a text animator, a tracker, a puppet pin and
  points selected by themselves, which it did the same with, and a refused Cut leaves the clipboard as it was. So it is
  where the clipboard would not hold all that is taken: puppet pins with an effect, the shapes of masks on two layers.
- Cut of Time Remap or of a mask's path with an effect or a mask is refused also when it has keyframes. The keyframes
  went and the rest stayed.
- A property of a layer that is no longer selected (after Duplicate or Select Next Layer) is not what Copy and Cut
  take, and one selected with others on another layer leaves the first layer selected. Cut copied the property and took
  the layer.
- Delete with only a property selected leaves its layer, and says how to delete the layer. The whole layer went. It went
  too for a mask that an Undo had taken back; selecting a property that is not there is refused now.
- What is selected instead of a mask, or of a property with keyframes, is what Delete and Cut take. They took the mask's
  points, or the keyframes, that had been selected before.
- Delete and Cut take nothing of a locked layer. A mask, an effect or keyframes selected before it was locked went.
- Giving a layer a turned parent, taking it away or deleting it keeps what the layer's separate Position dimensions do
  between their keys. It is refused, with the layer's name, when they have keys at different times or are eased in ways
  that cannot be added up, for its movement would be lost. The layer stood still, or moved elsewhere. A dimension the
  parent does not change keeps its keys as they are, with their speeds.
- A layer is not given a parent that is scaled to zero at the current time, nor taken from one, by deleting it either:
  the keys of its Position all became one place.
- A turned layer keeps its angle when it gets a mirrored parent, leaves it or gets another one.
- Deleting a project item whose layer is a parent keeps the layers under it in place, as deleting that layer does. A
  layer parented in a composition that is not open is placed by that composition's current time, not the open one's.
- A motion path keeps its bends when its 2D layer gets a turned or scaled parent, or loses one. Its tangents kept
  their old direction and length, so the layer left its way between two keys.
- Center Anchor Point leaves an animated layer looking the same at every time, not at the playhead alone. A keyframed
  anchor point and position move as a whole, with their timing, easing and paths, and no keyframe is added. It works
  for 3D layers and for footage whose pixels are not square. Where the layer would have to move (scale or rotation
  that changes over time, an expression, Auto-Orient), nothing changes, and the message names the layer and the property.
- An adjustment layer can take a 3D cube or model as its track matte. Its effects did not show at all.
- An export cut into several files has the same frames as one file. With fields or 3:2 pulldown the frames at each
  join could repeat.
- After Trim Comp to Work Area the playhead is inside the composition, and the layers outside the work area are not
  heard, or blended into the last frame, where the composition is nested in a longer one.
- Nested markers follow an expression on Time Remap, and a nested composition that preserves its frame rate.
- Slip Edit keeps a reversed layer on its source after a change of the composition's frame rate. A slip by zero
  frames could move it.
- layer.addMarker, marker.set and the other commands that take a time of a composition also take a `frame`. It was
  ignored, and a layer marker given a frame replaced the one at the playhead.
- Separate Dimensions keeps the movement of automatic keyframes next to a Hold. The layer could still leave its path
  sideways.
- Reversing keyframes, or pasting them into a reversed layer, no longer freezes the movement into a Hold keyframe.
  Speeds pasted between two reversed layers keep their direction.
- Pasting property values together with keyframes either adds both or changes nothing. Paste leaves locked layers
  alone, and adds only what was copied last.
- comp.settings answers an agent with the settings it was given, and with all of them for a duration. Writing back
  the duration read after a change of the frame rate leaves the composition as it is.
- The design check for covered text takes a mask's opacity and soft edge into account, and no longer misses text
  covered by a glow or fill that reaches past the layer's mask.
- Lift and Extract Work Area remove a parent or track matte as Clear does: its children stay in place, and both
  pieces of a cut layer lose the matte. One piece kept a link to the removed layer. Split Layer skips locked layers.
- When Scene Edit Detection cannot pre-compose one of the scenes, the layer stays in one piece. It was left
  split, with some of the scenes pre-composed.
- Freeze on Last Frame keeps the easing or Hold it cuts through, and freezes the last frame that shows after a
  change of the frame rate. An expression on Time Remap stops at the frozen frame instead of playing on.
- Deleting a parent layer's source in the Project panel keeps its children in place, just as deleting the layer in the
  Timeline does. The children used to jump to their parent-relative coordinates. When a rotated or skewed
  parent would leave a child with movement lost between its separate Position keys, Delete and Cut now stop and
  name the child. A refused layer cut leaves the clipboard alone.
- Moving or trimming a layer to the current time, stretching it around the current frame and freezing that frame
  now use the playhead of the named composition. Composition and layer markers, animated text, transforms
  and masks use that frame too, leaving keys at the active viewer’s time alone, and Center Anchor Point takes the
  centre of the content at that frame. Parenting to a moving layer
  keeps the child in place at the named composition’s current frame. Setting the work area start or end
  at the playhead and choosing a poster frame also use that composition’s time.
  Pasting keys, changing camera, light or material settings and adding Puppet pins use the
  target playhead too. Saving or queuing a PNG frame, cropping to animated layer bounds and
  protecting an intro or outro use the same time.
- Slip Edit on a reversed layer can reach the first and last source frames without slipping past either one.
  A reversed layer using the whole source could move by a frame even when asked to slip by zero frames.
- Nested markers on a time-remapped layer follow the first frame that reaches them, including during
  backward playback. Earlier markers used to pile up at the In point on trimmed or frozen layers.
  Changing the composition frame rate keeps markers on the first visible frame and the last partial frame.
- Trim Comp to Work Area keeps layers outside the work area hidden and at their original length. Their out point
  could land before their in point, leaving them invisible even when moved back into the composition.
- At a lower output frame rate, a short Render Queue range could export a blank frame or show the next shot.
  The frame and both fields now stay inside the selected range, including with 3:2 pulldown.
- An export that shows or plays footage which is missing or cannot be decoded fails with the file's name. The movie was
  written without the picture or the sound, and the export reported success.
- An export that fails or is stopped takes away the files it wrote, and leaves one that something else has changed since.
  A sequence answers with its own frames only, not with those a failed one of the same name had left.
- A composition too large to hold in memory opens and previews at a coarser scale, and an export that cannot be held is
  refused before it starts, with its size; its sound alone (WAV, AIFF) still exports. The first frame ended the editor.
- Cut with only a property selected leaves its layer, and says how to cut the layer. The whole layer went.
- Pasting a selected effect parameter now transfers its value, keyframes, expression or property link to the matching
  effect on another layer, even when that layer has other effects above it. Pasting keys to a named property looks
  it up on each destination layer and leaves unrelated properties alone if the target is missing.
- Pre-composing keeps the place of layers that are parted from their parent. It is refused, with the layers' names, when
  it would part a layer from its track matte, or when the parent turns or skews a layer whose separate Position
  dimensions have keys at different times, for its movement would be lost.
- An adjustment layer's track matte now limits where its effects change the picture underneath. The whole adjustment
  area used to change even outside the matte.
- A layer that gets a parent with non-square pixels, or loses one, keeps its place and its width.
- Duplicating a composition in the Project panel keeps its Controls connected to the copied layers, including linked
  properties and media slots. Nested compositions keep their instance overrides when copying the composition or
  duplicating, pasting or splitting a layer in the timeline.
- Converting a marker respects Lock Markers on the source and every destination. If one of the selected layers
  has its markers locked, the composition marker stays in place and no layer receives a copy.
- Collect Files keeps the frames of an image sequence in a folder of their own with their names, takes the files of
  proxies and those that effects link, and names each file it cannot read. Frames were numbered anew and got mixed up.
- Collect Files writes over nothing in the folder it collects into: a file whose name is taken gets a number.
- Remove Unused Footage, Reduce Project and Consolidate All Footage keep the footage an expression names.
- Undoing a long way back keeps the document's comments and what a newer version stored in the file. A step further back
  than what others have changed since is refused with that reason. It took their changes back too.
- The person's Undo leaves the keyframes an agent wrote, and the agent's undo takes back those alone.
- Keyframes an agent writes back as it read them keep roving, their colour label and the depth of their tangents.
- Separate Dimensions keeps the speed of each Position axis at an eased key. After a Hold, a layer moving
  straight down could jump sideways off the composition.
- A `width` or `height` out of range is refused with the range. It was cut to the range, or wrapped around.
- `comp` given by a name that several compositions have is refused with their ids. The first of them was taken.
- A nested composition that preserves its frame rate stops at its exact end, even when a frame rate change
  leaves part of a frame. Extending the layer or remapping to the end could show an extra frame.
- A GIF of a composition faster than 50 frames a second lasts as long as the composition.
- Enabling Time Remap keeps a reversed layer at its original speed. Freeze on Last Frame holds the final frame over
  the extension and lets the rest of the layer play backwards. It also keeps earlier Time Remap keys and
  an existing Freeze Frame on a layer playing forwards.
- A file larger than 1 GB is refused at import with its size, and a refused file is not kept in memory. Footage a project
  has already is read whatever its size.
- Footage whose file is there and cannot be read is named with the reason when the project opens and by `motion_check`.
- Purging memory lets go of the files of footage the project no longer has, but for what is being rendered.
- Paste names the layer it cannot add if its source has been deleted or a composition would contain itself,
  even through another composition. It used to add the layers with broken links.
- A comment written while the file is being saved stays unsaved until the next save.
- An agent's `layer.set` with `start` and `duration` puts the layer where it says. A start past the layer's
  old end was held one frame before that end, and the layer was cut short.

- An effect's setting that names a layer (`ccImageWipe`'s `layer`) takes the id the tools give, `"layer:7"`,
  or `null` for none, and is answered as that id. It was taken without a word and left empty.
- Numbered pictures of different sizes (`line1.png` and `line2.png`, two titles) are imported as pictures, each
  where it was picked, unless a sequence is asked for with `sequence: true` or `frameRate`. `file.import` answers
  which pictures became one item (`sequences`).
- A path without tangents is straight lines, for a shape's path and a mask's. It was refused, and the
  refusal did not say what a path looks like.
- In a project two people have open, an agent adds and changes layers with the commands `motion_commands`
  lists. They were refused as unknown commands.
- A recipe's answer (`video.storyboard`, `video.montage` and others) names what it made by the ids the next
  command takes. The members a recipe has of its own were bare numbers.
- A refused `motion_preview` says what is wrong in seconds, by `comp:1` and with a range as `{start, duration}`, as the
  agent gives them, and the time it suggests shows the last frame. It answered in ticks, and a range given as
  `[0, 1]` was read as two ticks.
- An export that fails while it draws a frame says which frame and why.
- A failed run of an agent on a project edited live no longer loses the agent's undo steps: a change undone
  back to what was saved leaves nothing unsaved there either.
- An edit undone while it was being saved is saved as undone. The project counted as saved, and its file kept the
  edit.
- A host's change (`origin: "system"`) is no undo step: your own Undo and Redo go on around it, and what the
  host wrote stays, however far back you go. Undo took back the host's change.
- Undo and Edit ▸ History name the steps they took back and no other. History stops at the first step that cannot be
  undone and says why. In a project two people have open, Undo could name a step already taken back.
- Text being typed in an expression's field stays when the expression changes meanwhile. A function chosen
  from the menu just after a commit could go into the text before it. What you type right after letting a
  pick-whip go stays too, beside the reference; the reference's text could replace it.
- Time-Reverse Keyframes and Paste Reversed Keyframes now mirror an eased value curve
  with custom velocities. A rotation could briefly turn the wrong way after reversal.
  Pasting also keeps the easing when either layer plays backwards or at a different speed.
- `motion_check` no longer reports that a solid covers a caption when the caption ends before
  the solid's iris transition opens.
- Exporting text as shapes to Lottie keeps the fill and stroke of each styled character
  range. A multicolour title could come out entirely in the first letter's colour.
- `motion_export` now tells the agent when a Lottie JSON or dotLottie file leaves
  out an effect. The summary and the `note` field include the export warnings.
- Layers copied with property links now follow the original when an effect or parameter name contains a slash,
  such as Shadow/Highlight or Screen Shrink/Grow. Both absolute and relative links work.
- `comp.settings` now returns the saved duration in seconds and the exact frame rate as a fraction
  through `motion_run`. Both values can be used again as they appear in `motion_inspect`.
- Scene Edit Detection checks whether each piece can be pre-composed before splitting a layer.
  A refusal to lose separate Position keys could leave the layer cut and add undo steps.
- Split Layer, Lift Work Area and Extract Work Area now keep the later pieces linked to the
  corresponding parent and track matte, including layers that start at the split or inside or
  after the work area. A layer cut together with its alpha matte could disappear after the cut.

## 0.2.2026122601

- A host's steps through the tools (`origin: "system"`) take the parameters and ids `motion_commands` lists, on a file that is open too, and answer the same ids. The kit read them as its editor's own calls and refused what the guide shows, such as `layer.add`.
- The summary of a project says what is in it (`2 compositions, 9 layers, 6 s`, or `empty`). It was the size of the picture.
- The editor reads the fonts a project's text is set in and no others: a title in English loads 0.4 MB. Every
  project loaded 15.6 MB of them, Chinese and Korean included.
- `media.cutsOnBeat` finds a cut in the dark, and the first and last frame of a card on black: such a change moves
  few levels of light, and one fixed threshold passed it over. It no longer takes the flickering light of an old
  film for cuts, and where light flickers beside a cut it answers the cut's own frame.
- `footage.analyze` answers each shot from its first frame, and `video.montage` cuts from the same shots. A
  movie is sampled four times a second (less often past three minutes), and a shot started at the nearest
  sample: up to three frames off at 24 frames a second.
- A feathered mask whose path runs past its layer no longer fades the layer's own edges. The path was
  cut at the layer before it was blurred, so a layer wholly inside a mask with a wide feather was
  darker towards every edge.
- An image sequence is read as its frames are drawn. Every file of it was read on import and each time
  the project opened, and kept: 1,754 frames of film in two passes took 4.9 GB before the first frame.
- An agent exports a stretch of pictures: `motion_export` to png or jpg with a `timeSpan` writes one
  numbered file for each frame. It failed with "answered no `data`".
- An agent composites in floating point: `comp.settings` takes `bitDepth` (8, 16 or 32, for the whole
  project) and `motion_inspect` reads it, `file.import` takes `preserveRgb` to keep an EXR's linear
  values as they are, and `motion_check` reports `motion.clipped-light` when a composition below 32
  bits a channel shows an EXR, whose light above white it cuts.
- A sequence whose files are named by their number alone takes its folder's name with it,
  `beauty/[0001-0250].exr`. Two of them had the same name.
- An agent's export of a movie larger than about 48 MB finishes. The movie was one message of more than the Kit
  Protocol's 64 MiB, which the host drops unread, and `motion_export` never answered. Files of more than 32 MB are
  handed over in chunks (`file.takeOutput`).
- A text is drawn in the installed font it names: the kit asks its host for it (engine contract E9b), and draws the
  text again once it has it. Fonts a person installed for themselves were never found, only the system's. The font
  menu and `text.fonts` list the families the host has.
- `motion_export` takes the id `motion_inspect` lists for `comp`, `comp:3`. It knew the number and the name only.
- `motion_export` takes a `bitrate` for mp4, in bits per second. H.264 was always 10 Mbit/s.
- An agent's `file.import` takes `sequence` and `frameRate`: numbered pictures always came in at 30 frames a second.
- An agent's `layer.add` takes `name` for kind item, as for every other kind.
- A path string given for an effect's file setting (`applyColorLut`'s `lut`) is refused with the form a file takes.
- A soloed layer that is only seen, such as a shape, silences the other layers, in playback and in an
  export. Only soloing a layer with sound did.
- The sound effects are the Kition SDK's, shared with the other kits; what a project stores, their
  parameters and ranges are as before, and so is what they do to a sound. Only Reverb is another room, about
  as loud, as bright and as long: its echoes come at other times, and a single steady note may be louder or
  quieter in it.
- In playback Reverb with a Reverb Time near four seconds or more, Flange & Chorus with many voices far
  apart, and a narrow low band of Parametric EQ no longer lose their late part.
- Sound follows its picture on a layer that is stretched, runs backwards or has Time Remap: it is as much
  slower and deeper or faster and higher, runs backwards, and is silent where the picture stands still. A
  stretched layer sounded rough, a reversed one was silent, and Time Remap only moved the picture.
- What an effect still holds of a sound goes on for as long as it lasts, in playback and in an export: long
  echoes ended after ten seconds. A keyframed setting of an effect, a keyframed level and a rising Tone go
  smoothly and sound the same in both; they went in steps, longer ones in an export than in playback.
- The echoes and the reverb of a Tone or a Storyboard Score start with its layer. They were heard at its in
  point as if it had sounded before.
- A sound effect's setting that a keyframe or an expression takes past the end of its control acts as that
  end. Bass of 500 % was a boost of 60 dB.
- A damaged sound file is an error of the file and no longer stops the editor. ALAC in CAF, and A-law and
  mu-law in QuickTime, can be read. Of a film with several sound tracks the first that holds anything is heard.

## 0.2.8

- An agent's run with `basis` works on a project that is open in an editor. The editor's page answered
  what a step depends on by the editor's own ids, and `comp.settings`, `comp.new`, `layer.set` and
  others were refused as an internal error.
- `motion_check` looks for covered and cut text in the frames as they are drawn. It did not run
  expressions, which most text presets move by, so it judged such a text as it is before its
  entrance, at 0 s: a subtitle that comes in later was reported as hiding the title. A text nobody
  can see at a time (its preset keeps every character transparent, or the layer is) is not covered,
  covers nothing and is not cut then; one that is covered or cut once it is in is reported, at that
  time.
- An agent's `comment.add` and `comment.move` take the ids the tools answer in their `anchor`
  (`layer:4`, `comp:1`), and `comment.list` answers the same ids. `layer:4` was refused as no layer;
  only the bare number worked, which every other command refuses and these now do too.
- The `time` of an agent's comment is a number of seconds, in the `anchor` of `comment.add` and
  `comment.move` and in what `comment.list` answers, as every other time an agent writes or reads.
  It was ticks (254016000000 a second).
- So are the times an agent still met in ticks: the `duration` of a scene of `video.storyboard`
  (`1.5` was refused), the values of Time Remap's keys in `prop.get` and `prop.set` (keys read could
  not be written back), and the times the recipes answer (`layer.shake`, `layer.handheld`,
  `layer.hop`, `video.storyboard`, `video.montage`, `footage.analyze` and others).
- A preview (`file.render`) a host asks for as the agent, in the process that serves the agent, is
  drawn at the second asked for; its time was converted twice and refused.
- Every example in `agent/guide.md` runs as it is written; two were parameters without their tool.
  The guide's first one, `motion_media {"command":"analyze","file":…}`, always failed in
  `@kition/cli` 0.2.11.
- Korean text is drawn in NanumGothic when its font has no Korean and the machine has none: in the
  editor, a preview and an export. It showed as boxes.
- `kit.json` claims conformance level `agent-ready`.
- What `footage.analyze`, `media.audioReport` and `media.cutsOnBeat` answer says of every time in it
  that it is one, so `motion_media` answers the shots, the music, the visual cues, the silences and
  the black spans in seconds; they were in ticks.
- `motion_inspect` with `preview: true` draws at the `scale` asked for up to 4096 pixels on the longer
  side; without `maxSize` it was cut down to 1024, so `scale: 2` was not twice `scale: 1`. The gaps
  of a contact sheet scale with it.
- `motion_check` and `motion_inspect` tell a stored value the schema does not allow
  (`motion.invalid-value`), and a tool call with an argument the tool does not have is refused.
- A project is read in the current stored form only: a frame rate stored as `{num, den}`,
  `Project.attrs.renderTemplates` (a default's `template`), `Comp.attrs.graphicsTemplate` and a
  precomp layer's `templateProps` group are no longer read (a frame rate `{num, den}` is refused
  with an error naming `numerator`).
- New effect Audio Scope (`audioScope`, Generate): a stereo audio layer moves a beam as on an XY
  oscilloscope, the left channel sideways and the right channel up and down. The beam is thinner
  where it runs faster, and what it drew before fades (`persistence`, `afterglow`).

## 0.2.7

## 0.2.6

- A document template belongs to the host and the SDK: the kit's own project template library is
  gone (`template.list`, `template.thumbnail`, `template.add`, `template.saveAs`,
  `template.delete`, `file.newFromTemplate`, the settings `project.useTemplate` and
  `project.templatePath`); any `.kmotion` serves as a template through the host.
- A composition's exposed properties are its controls (`control.*`, the Controls panel; was
  `templateProps.*` and Graphics Templates), stored as `Comp.attrs.graphicPreset` and the layer
  group kind `controls`; the Render Queue's saved settings are presets (`renderQueue.listPresets`,
  `savePreset`, `deletePreset`, `setPresetDefault`, `applyPreset`, `app.renderPresets`, the
  parameter `preset`, stored as `Project.attrs.renderPresets` with `SlotPreset.preset`). The old
  names are not read.

- Comments follow the one permission rule by the person's role (KitCommon CM-C12): the editor sets
  the role (`setCommentRole`); one who may edit deletes and moves any comment or thread, one who may
  only comment only their own comments and a thread whose every comment is theirs, one who may only
  view changes nothing. `comment.move` and `comment.delete` take `author` like `comment.edit`.
- A comment keeps the people its text mentions (`mentions`, `kdm.CommentMentions`, KitCommon
  CM-C13): `comment.add`, `comment.reply` and `comment.edit` take and check them, `comment.list`
  gives them back, and the `Comment` type declares the field.
- The engine reconciles the comments part the host stored (`reconcileComments`, Kit UI protocol
  UI-R8): a `.kmotion` holds its comments, so the part is a mirror and only gives back the authors'
  and mentioned people's user ids, by comment id, as one `system` change labelled `comments`.

## 0.2.5

- Changes since 0.2.4.

## 0.2.4

- Changes since 0.2.3.

## 0.2.3

- File import accepts a single file in `path` or a batch in `paths`. Sending both is refused before importing.
- Comment navigation resolves the current anchor and cycles through open threads with a surviving location.
- The manifest declares KHP 202612. The document format is unchanged.
- Activate a comment with Enter or a double-click to return to its composition and frame.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.
- The Render Queue reads and takes one spelling: an item's `index` and `renderQueue.move`'s `to` are places counted from 1, as `renderQueue.list` reads them (0 is refused); `format` in `renderQueue.add`, `renderQueue.setOutputModule` and `render.addOutputModule` takes the stored words (`h264`, `hevc`, `av1`, `proRes`, `webm`, `pngSequence`, `jpegSequence`, `tiffSequence`, `exrSequence`, `gif`, `wav`, `aiff`), not `png` or `prores`. `view.zoom` takes `zoom`, a ratio (1 = 100%), not `percent`. A gradient property takes back the shape it reads: `{colors: [{position, color}], opacities: [{position, opacity}]}` (or a list of colours spread evenly); `[position, color]` pairs are refused.
- `file.import` takes its files as `paths`, always a list (one file is a one-item list); `path` is refused, naming `paths`. `file.importMultiple` (File ▸ Import ▸ Multiple Files…) is removed: `file.import` with several paths does the same. An import answers the `ids` of every item it made (the compositions first); there is no `comps` list, and `file.importTimeline` has no `comps` or `allComps` (its `ids` list the compositions, top-level sequences first, then footage, solids and the folder).
- Settings carry no unit in their names: `autoSave.interval` (whole milliseconds; 60000 to 14400000), `import.sequenceFrameRate` (fps), `export.segmentMovieSize` (MB), `disk.diskCacheMaxSize` (GB), `memory.ramReserved` (GB), `memory.layerCacheSize`, `memory.mediaCacheSize`, `memory.previewCacheSize` (MB); `prefs.pages` states each unit. `template.saveAs` takes `embedLimit` (MB). The old names are not read.
- `view.simulateOutput` takes a profile's word or null (no simulation), as `view.displayColor` reads it; "none", "off" and labels are refused with the words. `import.dragImportAs` stores `file.import`'s `importAs` words; `video.device` is `floatingWindow` or `fullScreen`; every choice setting refuses a value that is not one of its words.
- An image sequence imported through the headless kit (an agent's `file.import {sequence: true}`) brings all its frames: a host that lends files but lists no folders gave only the first one, as a still. The run is now found by its numbered neighbours.
- Comment threads on layers or at a point of a composition, at a time: the frame's comments panel and pins over the viewer; comments are not part of undo.
- `.kmotion` is the shared native container: `mimetype`, `meta.json` (the document id) and `content.json` (the project's KDM content); a byte copy is the same document, `file.fork` makes a new one, entries the kit does not know are kept, and a project in the earlier JSON layout is refused.
- A `.kmotion` is read and written by kition-sdk's shared document container, and what it holds follows the shared value rules: lower camelCase member names and words, a `kind` on every value of several shapes (property values, layer sources, item kinds, group kinds, parameter controls), no `null`, and footage files, image-sequence frames and proxies as stored links of kind `media`. Commands, the project JSON and the editor use the same form. A file in the earlier form is not read.
- The editor's frame follows the redesign: no Project button in the top bar (View ▸ Project Panel), File ▸ New Folder beside the host's New, an icon of its own on every menu row, autosave on.

## 0.1.0

First public version.
