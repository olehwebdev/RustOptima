import { useQuery } from "@tanstack/react-query";
import { api, type Report } from "./api";

/** Saved benchmark reports, newest first. */
export function useBenchmarks() {
  return useQuery({ queryKey: ["benchmarks"], queryFn: api.listBenchmarks });
}

/**
 * A run where the game was in the background for half the time or more
 * measures the background limiter, not the PC: it gets no verdict and is
 * never used as the baseline for "vs previous".
 */
export function mostlyUnfocused(r: Report): boolean {
  return (r.unfocusedS ?? 0) * 2 >= r.durationS;
}
