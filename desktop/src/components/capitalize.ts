/** `text` with its first letter in upper case: "plus" becomes "Plus". */
export function capitalize(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}
