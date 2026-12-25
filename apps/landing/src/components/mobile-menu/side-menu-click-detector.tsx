'use client'
import { VStack } from '@devup-ui/react'
import { MouseEvent } from 'react'
import type { PropsOf } from '@/types/props-of'

import { useSheet } from '../sheet'

export function SideMenuClickDetector(
  props: PropsOf<typeof VStack<'div'>>,
) {
  const { setIsOpen } = useSheet()
  const handleClick = (e: MouseEvent) => {
    if (!(e.target instanceof HTMLElement)) return
    const sideMenuElement = e.target.closest('div[aria-label="side menu"]')
    if (!sideMenuElement || sideMenuElement?.getAttribute('aria-expanded'))
      return
    setIsOpen(false)
  }
  return <VStack onClick={handleClick} {...props} />
}
