import type { ComponentProps, ElementType } from 'react'

/**
 * Props of a devup-ui component fixed to one tag, e.g. `PropsOf<typeof Box<'div'>>`.
 *
 * Since @devup-ui/react 1.1 such an instantiation requires `as`; a wrapper has
 * already chosen its tag, so callers must not be asked for it.
 */
export type PropsOf<T extends ElementType> = Omit<ComponentProps<T>, 'as'>
