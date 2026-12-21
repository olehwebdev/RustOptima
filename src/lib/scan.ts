import { useQuery } from "@tanstack/react-query";
import { api } from "./api";

/** The PC scan is shared by Overview, System and the sidebar. */
export function useScan() {
  return useQuery({ queryKey: ["scan"], queryFn: api.scanPc, staleTime: 5 * 60_000 });
}
