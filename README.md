<div align="center">

# Kition Motion

**Kition Motion: a motion graphics editor with keyframes and effects, for people and AI agents**

Keyframes · Text, shape and solid layers · Effects · Masks · MP4 rendering · Tools for agents

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-5645d4)](LICENSE)
[![npm: @kition/sdk](https://img.shields.io/npm/v/@kition/sdk?label=%40kition%2Fsdk&color=5645d4)](https://www.npmjs.com/package/@kition/sdk)
[![KHP 202612](https://img.shields.io/badge/KHP-202612-5645d4)](https://github.com/kitharness/kitharness)
[![Engine: Rust](https://img.shields.io/badge/engine-Rust%20%2B%20WebAssembly-5645d4)](bindings/wasm)

[Use it in Kition](https://kition.ai) · [Embed it](#embed-it-in-your-app) · [Give it to your agent](#give-it-to-your-agent) · [Showcase](https://github.com/KitionAI/kition-showcase/tree/main/motion) · [Developer docs](https://developer.kition.ai) · [KHP](https://github.com/kitharness/kitharness)

</div>

A title, a logo sting or a lower third usually lives in one desktop program, on the one machine
that has the project. Reviews go back and forth as rendered videos, and every change means
opening that project again. An AI assistant can describe the animation you want, but it cannot
open the project and set the keyframes.

Motion puts a motion graphics editor in a browser tab, on a `.kmotion` project. You stack layers
on a timeline, set keyframes, add effects and render an MP4. The same engine runs headless for an
AI agent: it reads the composition, animates it with the editor's own commands, previews frames
and runs the same check. An agent's write names the revision it read, and a write that rests on
something you have since changed is refused instead of written over your work.

<img src="assets/readme/hero.png" alt="The Motion editor on a logo reveal for Lumen Studio at 4 seconds: a glowing gold ring around a prism, the wordmark, the Transform panel and five layers with their keyframes on the timeline." width="100%" />

## What it does

### Why Motion

- **Animate with keyframes.** Change a value at the current time and Motion sets a keyframe
  there. Ease the keys, or drive a property with an expression.
- **The layers motion design needs.** Text, shape, solid and null layers. Rename, parent, blend
  and trim them; text keeps Chinese, Japanese, Korean and emoji as you typed them.
- **Effects on any layer.** Apply an effect, set its parameters and reorder the stack. Draw a mask
  from its points, close it and feather it.
- **Export to video, pictures and Lottie.** Export… writes the composition as MP4, WebM, GIF, PNG
  or JPEG pictures, WAV sound, or Lottie, next to the project, and shows the frames as it renders.
- **Your agent animates the same project.** An AI agent reads the layers and their keyframes,
  animates them, previews a frame or a contact sheet, and fixes what the check reports. It can
  work in a draft that you review before anything changes.
- **It runs in your web page.** The editor embeds in any page and reads and writes through your
  storage. The engine is Rust, compiled to WebAssembly, and runs in a Web Worker.

### See it

<table>
<tr>
<td width="50%"><img src="assets/readme/see-1.png" alt="The prism layer selected at 1.1 seconds while it pops inside the ring, its Scale keyframed in the Transform panel, and every layer's keyframes on the timeline." /><br /><b>Keyframes</b>: the prism pops in on a keyframed Scale; the timeline shows every layer's keys.</td>
<td width="50%"><img src="assets/readme/see-2.png" alt="The Ring layer selected and the ribbon's Effects menu open with Gaussian Blur, Glow, Drop Shadow, Fill, Tint and Hue/Saturation." /><br /><b>Effects</b>: apply an effect to the selected layer; the ring's gold heat is the Glow effect.</td>
</tr>
<tr>
<td width="50%"><img src="assets/readme/see-3.png" alt="The ribbon's New layer menu open over the logo reveal, offering text, shape, solid, null and other kinds of layer." /><br /><b>Layers</b>: add a text, shape, solid or null layer from the ribbon or the timeline.</td>
<td width="50%"><img src="assets/readme/see-4.png" alt="The editor after exporting an MP4, with the message naming lumen-studio-logo-reveal.mp4 at the top." /><br /><b>Export</b>: the movie is written next to the project.</td>
</tr>
</table>

### Made with Motion

<table>
<tr>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/motion/ringed-planet-3d-title"><img src="assets/readme/made-1.png" alt="A documentary title, Outer Worlds, beside a lit 3D planet with a tilted ring on a starry night sky." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/motion/neon-sign-flicker"><img src="assets/readme/made-2.png" alt="A pink neon sign for the Night Owl café glowing in a dark frame." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/motion/solar-output-bar-chart"><img src="assets/readme/made-3.png" alt="An animated bar chart of solar output in 2026, four quarterly bars with their values." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/motion/festival-ticket-card-flip"><img src="assets/readme/made-4.png" alt="A festival ticket for Summer Sounds turned at a slight angle in 3D." /></a></td>
</tr>
</table>

Every sample is built with Motion's own commands. [See all of them](https://github.com/KitionAI/kition-showcase/tree/main/motion).

### Formats

| Opens | Creates | Exports |
| --- | --- | --- |
| `.kmotion` | `.kmotion` | `.mp4` |

## Quick start

### Use it in Kition

Open or create a `.kmotion` file in Kition and it opens in this editor. Kition's agent works on the
same project, with the same commands. [Download Kition](https://github.com/KitionAI/kition/releases/latest).

### Embed it in your app

Motion's editor is a static package you host yourself, mounted into your page with the Kition SDK's
[`@kition/sdk/embed`](https://www.npmjs.com/package/@kition/sdk). You keep the files and the users;
the editor reads and writes through the functions you give it.

1. Get the editor package from npm, `@kition/motion` (`npm pack @kition/motion`), and
   serve its `motion-ui/` folder as static files on its own origin, with the headers in the
   [embed reference](https://github.com/KitionAI/kition-sdk/blob/main/docs/platform/reference/embed.md).
2. Install the SDK and mount the editor:

```sh
npm install @kition/sdk
```

```ts
import { KitionEmbed } from '@kition/sdk/embed'

const editor = await KitionEmbed.mount(document.getElementById('motion')!, {
  kit: { id: 'kit.motion', url: 'https://kits.example.com/motion-ui/' }, // the package you host
  file: { id: 'ident-2026', name: 'Ident.kmotion' },
  storage: {
    read: async (id) => api.read(id),                                     // { bytes, version }
    write: async (id, bytes, { expectedVersion }) => api.write(id, bytes, expectedVersion), // refuse a stale version
    create: async (name, bytes) => api.create(name, bytes),              // a rendered MP4 becomes a new file
  },
})
```

Every save carries the version it read, so an edit made elsewhere is never written over. The
[embed guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/embed.md) adds people and
permissions, co-editing, and an agent working in the open editor.

### Give it to your agent

The engine also runs headless, and `kition`, the Kition SDK's command line, serves it as MCP tools
(`motion_inspect`, `motion_run`, `motion_check`, ...) on a folder of projects, for any MCP
client. Nothing is compiled: you need neither Rust nor the Kition app. Install `kition`, then
connect your agent in the folder:

```sh
npm install -g @kition/cli        # Node.js 20 or later; gives the kition command
kition agent add claude           # or codex, cursor: registers kition's MCP server
```

Without installing it:
`claude mcp add kition -- npx -y @kition/cli mcp --workspace "$PWD"`. Without Node.js, install
`kition` with `curl -fsSL https://github.com/KitionAI/kition-sdk/releases/latest/download/install.sh | sh`
(Windows: `irm https://github.com/KitionAI/kition-sdk/releases/latest/download/install.ps1 | iex`)
and run the same `kition agent add`.

`kition` holds no kit. The first time the agent opens a `.kmotion` file, through the
`kit_inspect` tool the server offers until Motion is installed, `kition` downloads Motion's
headless executable into `~/.kition/kits` and the motion tools appear. `kition kit install motion`
downloads it ahead of time, and `kition kit upgrade` moves it to the newest version. Claude
Desktop, Cursor, Codex and the other commands are in the SDK's
[agent guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/agent.md#connect-your-agent)
and [`kition` guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md). To run
a build of your own (working on the kit itself), see
[docs/development.md](docs/development.md#run-the-headless-kit-for-an-agent).

A real session on a copy of the logo reveal above, trimmed:

```text
> motion_inspect {"path":"ident.kmotion"}
Opened `ident.kmotion`: 1280 × 720
{"details":{"comp":{"duration":1270080000000,"frameRate":30.0,"height":720,"id":1,"name":"Lumen Ident","width":1280},"design":[],
  "info":{…,"layers":[…,{"animated":[{"name":"Scale","path":"transform/scale","times":[254016000000,381024000000]}],…,"id":131,"kind":"shape",…,"name":"Prism",…},
  {"animated":[{"name":"End","path":"contents/trim/end","times":[50803200000,330220800000]},…],…,"id":35,…,"name":"Ring",…},…]},…},"revision":"hym0",…}

> motion_run {"path":"ident.kmotion","basis":"hym0","steps":[
    {"command":"prop.addKey","params":{"layer":131,"path":"transform/rotation","time":{"seconds":1},"value":-90}},
    {"command":"prop.addKey","params":{"layer":131,"path":"transform/rotation","time":{"seconds":1.5},"value":0}},
    {"command":"keyframe.select","params":{"keys":[{"layer":131,"prop":"transform/rotation","time":{"seconds":1}},
                                                {"layer":131,"prop":"transform/rotation","time":{"seconds":1.5}}]}},
    {"command":"keyframe.easyEase","params":{}}]}
Ran 4 commands on `ident.kmotion` (saved): 1280 × 720 Changes: objects 1 changed.
{"changes":{"changed":[{"edits":[{"after":{"data":{…,"inEase":[{"influence":0.3333333333333333,"speed":0}],"inInterp":"bezier",…},
  "time":254016000000,"value":{"kind":"scalar","value":-90}},"before":null,…,"named":"transform/rotation.keys.0"},
  {"after":{…,"time":381024000000,"value":{"kind":"scalar","value":0}},"before":null,…,"named":"transform/rotation.keys.1"}],"id":131,"type":"Layer"}],…},
  "completed":[{"command":"prop.addKey","result":1},{"command":"prop.addKey","result":2},
    {"changed":false,"command":"keyframe.select","result":2},{"command":"keyframe.easyEase","result":2}],
  "diagnostics":{"new":[],"resolved":[]},"revision":"hym1","saved":true}

> motion_check {"path":"ident.kmotion"}
Checked `ident.kmotion`: the kit found nothing wrong.
{"diagnostics":[]}

> motion_export {"path":"ident.kmotion","to":"ident.mp4"}
Exported `ident.kmotion` as MP4 to `ident.mp4` (706186 bytes).
```

The agent read the composition and its layers with their keyframes, then made the prism turn as it
pops in: two Rotation keyframes on the Prism layer, from −90° at 1 s to 0° at 1.5 s, eased on both
sides. The check found nothing wrong, and the export rendered the five seconds to an MP4 beside the
project. The agent's guide is [agent/guide.md](agent/guide.md).

## Maturity

Version 0.2.2 · KHP 202612, conformance level `basic`.

| Works today | Partly there | Not yet |
| --- | --- | --- |
| Compositions: size, frame rate, duration, background and markers | Shape layers, paths and text animators | Settings that outlast the open project |
| Text, shape, solid and null layers; parenting, blending and trimming | Cameras, lights and 3D | Auto-save and crash recovery |
| Keyframes, Easy Ease and expressions | Motion tracking and stabilization | Loading effect plug-ins and installing scripts in the editor |
| Effects with their parameters; masks with feathering | The render queue and outputs other than MP4 | Relinking missing footage |
| Rendering to MP4; an agent that reads, animates and checks a project | The menus: some entries do nothing in the editor yet | Opening `.aep` projects |

Known gaps: [docs/gaps.md](docs/gaps.md). What's next: [docs/roadmap.md](docs/roadmap.md).

## Build and contribute

Build and test instructions are in [docs/development.md](docs/development.md). Read
[CONTRIBUTING.md](.github/CONTRIBUTING.md) before opening a pull request, and ask questions in
[Discussions](https://github.com/KitionAI/kition/discussions) or on [Discord](https://discord.gg/xKu4UZp3q8).

<!-- kition-family:begin (generated by kition-sdk from templates/community/repositories.json, its family; edit the data there, not this text) -->
## The Kition family

Kition is the open pro suite for AI: 16 kits, editors that people and AI agents use on the same files, and the products around them ([all repositories](https://github.com/KitionAI)).

| Product | What it is | Links |
| --- | --- | --- |
| Kition Desktop | The open pro suite for AI: 16 editors and an agent in one desktop app | [GitHub](https://github.com/KitionAI/kition) · [kition.ai](https://kition.ai) |
| Kition Showcase | Sample files for every kit | [GitHub](https://github.com/KitionAI/kition-showcase) · [kition.ai/showcase](https://kition.ai/showcase) |
| Kition SDK | Put Kition's editors in your product, and give the same files to your AI agent | [GitHub](https://github.com/KitionAI/kition-sdk) · [developer.kition.ai](https://developer.kition.ai) |
| `kition` command line | Install kits on demand and run them for your agent: `npx @kition/cli` | [developer.kition.ai](https://developer.kition.ai) · [Guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md) |
| Kition One | A self-hosted team workspace built on Kition's kits, with real-time co-editing | [one.kition.ai](https://one.kition.ai) |
| Kit Harness Protocol (KHP) | The open protocol between a kit and its host | [GitHub](https://github.com/kitharness/kitharness) · [kitharness.org](https://kitharness.org) |
| Kition Tessera | The design system for kits | [GitHub](https://github.com/KitionAI/kition-tessera) · [tessera.kition.ai](https://tessera.kition.ai) |
| Kition Universe | A 3D map of the kits and what they make | [GitHub](https://github.com/KitionAI/kition-universe) · [universe.kition.ai](https://universe.kition.ai) |
| Kition Fonts | The open fonts the editors use | [GitHub](https://github.com/KitionAI/kition-fonts) |

| Product line | Kits |
| --- | --- |
| Office | [Note](https://github.com/KitionAI/kition-note) · [Table](https://github.com/KitionAI/kition-table) · [Board](https://github.com/KitionAI/kition-board) · [Doc](https://github.com/KitionAI/kition-doc) · [Sheet](https://github.com/KitionAI/kition-sheet) · [Slide](https://github.com/KitionAI/kition-slide) · [PDF](https://github.com/KitionAI/kition-pdf) · [HTML](https://github.com/KitionAI/kition-html) |
| Design | [Photo](https://github.com/KitionAI/kition-photo) · [Vector](https://github.com/KitionAI/kition-vector) · [Layout](https://github.com/KitionAI/kition-layout) · [Design](https://github.com/KitionAI/kition-design) |
| Media | [Film](https://github.com/KitionAI/kition-film) · **Motion** |
| Engineering | [CAD](https://github.com/KitionAI/kition-cad) · [Scene](https://github.com/KitionAI/kition-scene) |
<!-- kition-family:end -->

## License

Apache-2.0 ([LICENSE](LICENSE)). Third-party licenses and notices are listed in [NOTICE](NOTICE)
and [docs/attribution.md](docs/attribution.md).

Portions of this kit are derived from a project dual-licensed under MIT or Apache-2.0, used here
under the MIT License and credited in [NOTICE](NOTICE).
