import { useQuery } from "@tanstack/react-query";
import { api } from "./api";

/** Saved benchmark reports, newest first. */
export function useBenchmarks() {
  return useQuery({ queryKey: ["benchmarks"], queryFn: api.listBenchmarks });
}
