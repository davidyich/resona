/** A small travelling sound wave, drawn at the same size as its neighbouring icon. */
export function Spinner({ size = 16 }: { size?: number }) {
  return (
    <svg
      className="process-pulse"
      width={size}
      height={size}
      viewBox="0 0 16 16"
      aria-hidden="true"
      fill="currentColor"
    >
      {[6, 12, 9, 5].map((h, i) => (
        <rect
          key={i}
          x={1 + i * 4}
          width="2.25"
          y={8 - h / 2}
          height={h}
          rx="1.125"
          style={{ animationDelay: i * 110 - 800 + 'ms' }}
        />
      ))}
    </svg>
  )
}
