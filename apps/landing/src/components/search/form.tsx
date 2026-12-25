'use client'
import { Box } from '@devup-ui/react'
import { useRouter } from 'next/navigation'
import type { PropsOf } from '@/types/props-of'

export function Form(props: PropsOf<typeof Box<'form'>>) {
  const router = useRouter()
  return (
    <Box
      as="form"
      display="contents"
      onSubmit={(e) => {
        e.preventDefault()
        const formData = new FormData(e.target as HTMLFormElement)
        const search = formData.get('search')
        if (search) router.push(`?search=${search}`)
      }}
      {...props}
    />
  )
}

export { Form as SearchForm }
