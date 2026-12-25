import { Flex } from '@devup-ui/react'
import type { PropsOf } from '@/types/props-of'

export function Effect(props: PropsOf<typeof Flex<'div'>>) {
  return (
    <Flex
      _active={{
        bg: '$border',
      }}
      _hover={{
        bg: '$cardBase',
      }}
      alignItems="center"
      borderRadius="100px"
      cursor="pointer"
      p="10px"
      styleOrder={1}
      transition="all .1s"
      {...props}
    />
  )
}
