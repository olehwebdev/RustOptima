export function Logo({ size = 28 }: { size?: number }) {
  return (
    <span className="flex shrink-0 items-center justify-center rounded-[7px] bg-lime" style={{ width: size, height: size }}>
      <svg width={size * 0.57} height={size * 0.57} viewBox="0 0 24 24" fill="none" stroke="#0B0B0C" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M4 17l5-6 4 3 7-9" />
      </svg>
    </span>
  );
}
