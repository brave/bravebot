import { useLayoutEffect, useRef, useState } from 'react'
import { fitPath } from '../truncate'

let measuring: CanvasRenderingContext2D | null = null

/**
 * A path on one line in code type, cut in the middle to the width it is given rather than to a
 * count of characters, keeping its last two segments where they fit and its filename where they do
 * not. Where it is cut, the full path is the accessible name and the tooltip, on an element the
 * keyboard can reach.
 */
export function FittedPath({ path, className, 'data-test': dataTest }: {
  path: string
  className?: string
  'data-test'?: string
}): React.JSX.Element {
  const element = useRef<HTMLElement>(null)
  const [shown, setShown] = useState(path)
  useLayoutEffect(() => {
    const code = element.current
    if (!code) return
    const fit = () => {
      const width = code.clientWidth
      if (!width) return
      measuring ??= document.createElement('canvas').getContext('2d')
      if (!measuring) return
      const style = getComputedStyle(code)
      measuring.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
      setShown(fitPath(path, (text) => measuring!.measureText(text).width <= width))
    }
    fit()
    const observer = new ResizeObserver(fit)
    observer.observe(code)
    return () => observer.disconnect()
  }, [path])
  const full = shown === path ? undefined : path
  return <code ref={element} className={`fitted-path${className ? ` ${className}` : ''}`} data-test={dataTest}
    tabIndex={full ? 0 : undefined} aria-label={full} data-tooltip={full}>{shown}</code>
}
