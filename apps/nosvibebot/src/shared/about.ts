import { useQuery } from '@tanstack/react-query'
import { type About, commands } from '../bridge/commands.ts'

/** Which NosVibeBOT this is and where it keeps its data; `undefined` until it has answered. */
export function useAbout(): About | undefined {
  return useQuery({ queryKey: ['about'], queryFn: commands.about, staleTime: Infinity }).data
}
