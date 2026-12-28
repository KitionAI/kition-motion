/**
 * The copies of files a project keeps (`KitModel` M30): an effect's file parameter (Apply Color
 * LUT's LUT, an OCIO config or file transform, Lumetri's LUTs) chosen in Effect Controls, and a
 * data footage item's text. The project names each by its asset reference
 * (`{ asset: "kition-asset:<sha256>", mime, name?, size? }`); the host keeps the bytes in its asset
 * store (Kit UI protocol section 7k), and the engine holds a copy to draw with.
 *
 * - A file chosen in a panel is kept in the host's store first ([`keepChosenFile`]), and refused
 *   with the person's notice where the host keeps no assets: its bytes never go into the project
 *   instead. The engine is handed the bytes before the parameter names them.
 * - Every asset the project names is kept in the host's store once ([`MotionAssets.sync`]): what
 *   an agent's command took in as text. The engine is handed the bytes of those it names and
 *   lacks (a collaborator's, a reopened project's), read from the host.
 *
 * The host and the engine come in as plain functions, so this module runs without a browser.
 */
import { assetHashOf } from '@kition/base/protocol'

/** A reference to bytes the host keeps (`KitModel` M30), as the engine lists them. */
export type AssetRef = { asset: string; mime: string; name?: string; size?: number }

/** The host's asset services, as the SDK offers them (`hostKeepsAssets`, `putAsset`, `getAsset`). */
export type AssetStore = {
  keeps(): boolean
  put(bytes: Uint8Array, mime: string, name?: string): Promise<string | null>
  get(ref: string): Promise<{ bytes: ArrayBuffer; mime: string } | null>
}

/** The engine's asset members (`assets`, `assetBytes`, `wantedAssets`, `addBlobs`). */
export type AssetEngine = {
  /** Every asset the project names. */
  assets(): Promise<AssetRef[]>
  /** The bytes of one, when the engine holds them (else empty). */
  bytes(ref: string): Promise<Uint8Array>
  /** The references of the assets it names and lacks. */
  wanted(): Promise<string[]>
  /** Hands it assets' bytes (a bundle, [`assetBundle`]); answers whether what it draws changed. */
  give(bundle: Uint8Array): Promise<boolean>
}

/** The media type of a file the project keeps, by its name's extension (the engine's `assets::mime_of`). */
export function mimeOf(name: string): string {
  const dot = name.lastIndexOf('.')
  const extension = dot < 0 ? '' : name.slice(dot + 1).toLowerCase()
  if (extension === 'json') return 'application/json'
  if (extension === 'csv') return 'text/csv'
  if (extension === 'tsv' || extension === 'tab') return 'text/tab-separated-values'
  if (['cc', 'ccc', 'cdl', 'xml'].includes(extension)) return 'application/xml'
  return 'text/plain'
}

/**
 * Assets' bytes as the engine takes them: `(64-character hex SHA-256, u64 LE length, bytes)` for
 * each (the kits' blob encoding).
 */
export function assetBundle(items: Array<{ ref: string; bytes: Uint8Array }>): Uint8Array {
  const kept = items.flatMap((item) => {
    const hash = assetHashOf(item.ref)
    return hash ? [{ hash, bytes: item.bytes }] : []
  })
  const out = new Uint8Array(kept.reduce((size, item) => size + 72 + item.bytes.byteLength, 0))
  const view = new DataView(out.buffer)
  let at = 0
  for (const { hash, bytes } of kept) {
    for (let i = 0; i < 64; i += 1) out[at + i] = hash.charCodeAt(i)
    view.setBigUint64(at + 64, BigInt(bytes.byteLength), true)
    out.set(bytes, at + 72)
    at += 72 + bytes.byteLength
  }
  return out
}

/** A file refused because the host keeps no assets; its message is the person's notice. */
export class FilesUnavailable extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'FilesUnavailable'
  }
}

/**
 * Keeps a chosen file's bytes in the host's store and hands them to the engine, before a panel
 * sets the parameter: answers the asset reference the parameter takes. Refused with `unavailable`
 * (the person's notice) where the host keeps no assets.
 */
export async function keepChosenFile(store: AssetStore, engine: Pick<AssetEngine, 'give'>, bytes: Uint8Array, name: string, unavailable: string): Promise<AssetRef> {
  if (!store.keeps()) throw new FilesUnavailable(unavailable)
  const mime = mimeOf(name)
  const ref = await store.put(bytes, mime, name)
  if (!ref) throw new FilesUnavailable(unavailable)
  await engine.give(assetBundle([{ ref, bytes }]))
  return { asset: ref, mime, ...(name ? { name } : {}), size: bytes.byteLength }
}

/**
 * Keeps the project's assets in the host's store and hands the engine the ones it lacks. One
 * `sync` runs at a time; a call made meanwhile runs once more after it.
 */
export class MotionAssets {
  private readonly kept = new Set<string>()
  private running: Promise<boolean> | null = null
  private again = false
  private readonly store: AssetStore
  private readonly engine: AssetEngine

  constructor(store: AssetStore, engine: AssetEngine) {
    this.store = store
    this.engine = engine
  }

  /** Answers whether the engine took bytes (what it draws changed). */
  sync(): Promise<boolean> {
    if (this.running) {
      this.again = true
      return this.running
    }
    const run = async () => {
      let took = false
      do {
        this.again = false
        took = (await this.once()) || took
      } while (this.again)
      return took
    }
    this.running = run().finally(() => {
      this.running = null
    })
    return this.running
  }

  private async once(): Promise<boolean> {
    if (!this.store.keeps()) return false
    const fresh = (await this.engine.assets().catch(() => [] as AssetRef[])).filter(({ asset }) => !this.kept.has(asset))
    for (const { asset: ref, mime, name } of fresh) {
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      if (bytes.byteLength && (await this.store.put(bytes, mime, name).catch(() => null)) === ref) this.kept.add(ref)
    }
    const wanted = await this.engine.wanted().catch(() => [] as string[])
    const found: Array<{ ref: string; bytes: Uint8Array }> = []
    for (const ref of wanted) {
      const asset = await this.store.get(ref).catch(() => null)
      if (!asset) continue
      found.push({ ref, bytes: new Uint8Array(asset.bytes) })
      this.kept.add(ref)
    }
    return found.length > 0 && (await this.engine.give(assetBundle(found)).catch(() => false))
  }
}
