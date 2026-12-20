import { invoke } from '@tauri-apps/api/core'
import type { LibraryArt } from './types'

export type ArtKind = 'cover' | 'wide' | 'square' | 'store'

const infoCache = new Map<string, Promise<LibraryArt>>()
const urlCache = new Map<string, Promise<string | null>>()
const kinds: ArtKind[] = ['cover', 'square', 'wide', 'store']

function artInfo(path: string): Promise<LibraryArt> {
  let entry = infoCache.get(path)
  if (!entry) {
    entry = invoke<LibraryArt>('library_art', { path })
    infoCache.set(path, entry)
    entry.catch(() => infoCache.delete(path))
  }
  return entry
}

function artUrl(path: string, kind: ArtKind, mime: string): Promise<string | null> {
  const key = `${path}\0${kind}`
  let entry = urlCache.get(key)
  if (!entry) {
    entry = invoke<ArrayBuffer>('library_art_image', { path, kind })
      .then(bytes => URL.createObjectURL(new Blob([bytes], { type: mime })))
      .catch(() => {
        urlCache.delete(key)
        return null
      })
    urlCache.set(key, entry)
  }
  return entry
}

function waitForImage(img: HTMLImageElement, url: string): Promise<boolean> {
  return new Promise(resolve => {
    let settled = false
    const finish = (ok: boolean) => {
      if (settled) return
      settled = true
      img.removeEventListener('load', onLoad)
      img.removeEventListener('error', onError)
      resolve(ok)
    }
    const onLoad = () => finish(true)
    const onError = () => finish(false)
    img.addEventListener('load', onLoad)
    img.addEventListener('error', onError)
    img.src = url
    if (img.complete && img.naturalWidth > 0) finish(true)
  })
}

async function hydrateOne(img: HTMLImageElement, path: string, prefer: ArtKind): Promise<void> {
  const info = await artInfo(path)
  const card = img.closest<HTMLElement>('.copy-card, .prewarm-row')
  if (info.backdrop && card) card.style.setProperty('--copy-backdrop', info.backdrop)
  const host = img.closest<HTMLElement>('.copy-art, .prewarm-art')
  const order = [prefer, ...kinds.filter(kind => kind !== prefer)]
  for (const kind of order) {
    const mime = info[kind]
    if (!mime) continue
    const url = await artUrl(path, kind, mime)
    if (!url) continue
    img.loading = 'eager'
    if (await waitForImage(img, url)) {
      img.dataset.artLoaded = 'ready'
      host?.classList.add('has-art')
      return
    }
  }
  img.dataset.artLoaded = 'missing'
  host?.classList.add('is-missing')
}

/** Load manifest artwork for every rendered copy card and prewarm row. */
export function hydrateLibraryArt(root: ParentNode = document): void {
  for (const img of root.querySelectorAll<HTMLImageElement>('img[data-library-art]')) {
    if (img.dataset.artLoaded) continue
    const path = img.dataset.path
    if (!path) continue
    img.dataset.artLoaded = 'pending'
    const prefer = (img.dataset.kind as ArtKind | undefined) ?? 'wide'
    void hydrateOne(img, path, prefer).catch(() => {
      infoCache.delete(path)
      img.dataset.artLoaded = 'missing'
      img.closest<HTMLElement>('.copy-art, .prewarm-art')?.classList.add('is-missing')
    })
  }
}
