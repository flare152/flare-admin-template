import { defineComponent, type Component } from 'vue';

const views = new Map<string, Component>();

/**
 * A pass-through component named after the route, so KeepAlive keeps and drops one page by route
 * name without every view declaring a unique component name.
 */
export function namedView(name: string): Component {
  let view = views.get(name);
  if (!view) {
    view = defineComponent({
      name,
      setup:
        (_, { slots }) =>
        () =>
          slots.default?.(),
    });
    views.set(name, view);
  }
  return view;
}
