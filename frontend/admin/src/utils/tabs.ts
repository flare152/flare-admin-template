/** Page-tab rules, free of Vue so they stay unit-testable. A tab is a route name. */
export type CloseKind = 'self' | 'others' | 'left' | 'right' | 'all';

/** The bar: home first, then pinned tabs in pinned order, then the other open tabs. */
export function arrange(
  home: string,
  pinned: readonly string[],
  open: readonly string[],
  allowed: (name: string) => boolean,
): string[] {
  const head = [home, ...pinned.filter((n) => n !== home)];
  return [...head, ...open.filter((n) => !head.includes(n))].filter(
    (n, i, all) => allowed(n) && all.indexOf(n) === i,
  );
}

/** Adds `name` to the open tabs unless the bar already shows it as home or pinned. */
export function openTab(
  open: readonly string[],
  name: string,
  home: string,
  pinned: readonly string[],
): string[] {
  return name === home || pinned.includes(name) || open.includes(name)
    ? [...open]
    : [...open, name];
}

/** The tabs a close action removes; fixed tabs (home, pinned) never close. */
export function closeTargets(
  kind: CloseKind,
  names: readonly string[],
  target: string,
  fixed: (name: string) => boolean,
): string[] {
  const at = names.indexOf(target);
  const pick =
    kind === 'self'
      ? [target]
      : kind === 'others'
        ? names.filter((n) => n !== target)
        : kind === 'left'
          ? names.slice(0, Math.max(at, 0))
          : kind === 'right'
            ? at < 0
              ? []
              : names.slice(at + 1)
            : [...names];
  return pick.filter((n) => names.includes(n) && !fixed(n));
}

/** Where to go when the active tab closes: its right neighbour, else its left, else home. */
export function nextActive(
  names: readonly string[],
  closing: readonly string[],
  active: string,
  home: string,
): string {
  const at = names.indexOf(active);
  const remains = (n: string) => !closing.includes(n);
  return (
    names.slice(at + 1).find(remains) ??
    names.slice(0, Math.max(at, 0)).reverse().find(remains) ??
    home
  );
}

/** `list` with `from` moved to where `to` is. */
export function move(list: readonly string[], from: string, to: string): string[] {
  const next = list.filter((n) => n !== from);
  const at = next.indexOf(to);
  if (!list.includes(from) || at < 0) return [...list];
  // Dropping on a later tab places it after that tab; on an earlier one, before it.
  next.splice(list.indexOf(from) < list.indexOf(to) ? at + 1 : at, 0, from);
  return next;
}
