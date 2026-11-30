type Translator = { has: (key: never) => boolean; (key: never): string };

/** A hint for one integration field: specific to the integration first, then general. */
export function fieldHint(t: Translator, kind: string, name: string): string | null {
  for (const key of [`hints.${kind}.${name}`, `hints.${name}`]) {
    if (t.has(key as never)) return t(key as never);
  }
  return null;
}
