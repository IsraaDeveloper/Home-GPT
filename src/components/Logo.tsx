import type { SVGProps } from "react";

/**
 * Logo HomeGPT: mark geometris satu warna (currentColor).
 * Huruf "H" yang juga terbaca sebagai dua bracket chat. Tanpa gradien, tanpa sparkle.
 */
const ARM_PATHS = [
  // batang kiri bawah
  "M3 12h4.5v8.5H3V12Z",
  // batang kanan bawah
  "M16.5 12H21v8.5h-4.5V12Z",
  // batang kiri atas
  "M3 3.5h4.5V12H3V3.5Z",
  // batang kanan atas
  "M16.5 3.5H21V12h-4.5V3.5Z",
  // palang tengah (memisah dua bracket)
  "M7.5 10.5h9V13.5h-9V10.5Z",
];

export function Logo({ size = 20, ...props }: { size?: number } & SVGProps<SVGSVGElement>) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      {...props}
    >
      {ARM_PATHS.map((d) => (
        <path key={d} d={d} fill="currentColor" />
      ))}
    </svg>
  );
}
