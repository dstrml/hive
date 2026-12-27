import { convertFileSrc, isTauri } from "@tauri-apps/api/core"
import { ImageOff, X } from "lucide-react"
import { createContext, useContext, useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"

export const ImageInLink = createContext(false)

export function localImageSource(path: string, turn: string) {
  if (!isTauri()) return ""
  return convertFileSrc(turn, "chat-image") + "?path=" + encodeURIComponent(path)
}

export function imageSource(source: string, turn: string) {
  if (!source) return ""
  if (/^data:image\/(?:png|jpe?g|gif|webp|avif|bmp|svg\+xml)(?:;base64)?,/i.test(source)) return source
  try {
    if (/^(?:https:)?\/\//i.test(source)) {
      const url = new URL(source.startsWith("//") ? "https:" + source : source)
      return url.username || url.password ? "" : url.href
    }
    let path = source.split(/[?#]/, 1)[0]
    if (/^file:\/\//i.test(path)) {
      const file = new URL(path)
      if (file.hostname) return ""
      path = file.pathname.replace(/^\/([a-z]:\/)/i, "$1")
    } else if (/^[a-z][a-z\d+.-]*:/i.test(path) && !/^[a-z]:[\\/]/i.test(path)) {
      return ""
    }
    return localImageSource(decodeURIComponent(path), turn)
  } catch {
    return ""
  }
}

function ImagePreview({ src, alt, close }: { src: string; alt: string; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const viewer = dialog.current!
    viewer.showModal()
    return () => viewer.close()
  }, [])
  return createPortal(
    <dialog
      className="image-preview"
      ref={dialog}
      aria-label={alt || "Image preview"}
      onKeyDown={(event) => event.stopPropagation()}
      onCancel={close}
      onClick={close}
    >
      <img src={src} alt={alt} referrerPolicy="no-referrer" />
      <button className="icon" title="Close preview" aria-label="Close preview">
        <X size={18} />
      </button>
    </dialog>,
    document.body,
  )
}

export function InlineImage({ src, alt = "", title }: { src?: string; alt?: string; title?: string }) {
  const linked = useContext(ImageInLink)
  const [failed, setFailed] = useState<string>()
  const [preview, setPreview] = useState(false)
  if (!src || src === failed) {
    return (
      <span className="image-fallback" title="Image unavailable">
        <ImageOff size={15} aria-hidden="true" />
        {alt || "Image unavailable"}
      </span>
    )
  }
  const image = (
    <img
      src={src}
      alt={alt}
      title={title}
      referrerPolicy="no-referrer"
      loading="lazy"
      decoding="async"
      onError={() => setFailed(src)}
    />
  )
  if (linked) return image
  return (
    <>
      <button
        type="button"
        className="inline-image"
        aria-label={alt ? "Enlarge " + alt : "Enlarge image"}
        onClick={() => setPreview(true)}
      >
        {image}
      </button>
      {preview && <ImagePreview src={src} alt={alt} close={() => setPreview(false)} />}
    </>
  )
}
