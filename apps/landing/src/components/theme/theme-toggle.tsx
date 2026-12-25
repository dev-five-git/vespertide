'use client'

import { Button, setTheme, useTheme } from '@devup-ui/react'
import type { PropsOf } from '@/types/props-of'

export function ThemeToggle(props: PropsOf<typeof Button<'button'>>) {
  const theme = useTheme() as 'light' | 'dark' | null
  return (
    <Button
      bg="transparent"
      border="none"
      cursor="pointer"
      onClick={(e) => {
        e.nativeEvent.stopImmediatePropagation()
        setTheme(theme === 'light' ? 'dark' : 'light')
      }}
      p="0"
      styleOrder={1}
      {...props}
    />
  )
}
