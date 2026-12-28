/**
 * The host's asset store and the engine's asset members as the editor uses them (assets.ts): the
 * SDK's `hostKeepsAssets`, `putAsset` and `getAsset` for one host connection, and the engine's
 * `assets`, `assetBytes`, `wantedAssets` and `addBlobs`.
 */
import { getAsset, hostKeepsAssets, putAsset, type HostConnection, type KitEngine } from '@kition/base/editor'
import type { AssetEngine, AssetRef, AssetStore } from './assets'

export function hostAssetStore(host: HostConnection): AssetStore {
  return { keeps: () => hostKeepsAssets(host), put: (bytes, mime, name) => putAsset(host, bytes, mime, name), get: (ref) => getAsset(host, ref) }
}

export function engineAssets(doc: KitEngine): AssetEngine {
  return {
    assets: async () => JSON.parse(await doc.invoke<string>('assets')) as AssetRef[],
    bytes: async (ref) => new Uint8Array(await doc.invoke<Uint8Array>('assetBytes', ref)),
    wanted: async () => JSON.parse(await doc.invoke<string>('wantedAssets')) as string[],
    give: async (bundle) => (await doc.invoke<boolean>('addBlobs', bundle)) === true,
  }
}
