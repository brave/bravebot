/**
 * `text` with each formatting character (zero-width, joiners, bidirectional controls: Unicode `Cf`)
 * and each control character written out as its code point, such as `<U+202E>`. React escapes
 * markup, but a character that draws nothing or reorders what follows it still reaches the screen
 * as itself, so a name a service supplied could hide part of itself or read as another. Used for
 * what is shown only; the text a request carries stays as it was.
 */
export function visibleFormatting(text: string): string {
  return text.replace(/[\p{Cf}\p{Cc}]/gu, (character) =>
    `<U+${(character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}>`)
}
