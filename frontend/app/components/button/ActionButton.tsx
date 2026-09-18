/**
 * A big ass button for important user action.
 */
export default function ActionButton({
  children,
  className,
  ...buttonProps
}: React.ComponentProps<"button">) {
  return (
    <button
      {...buttonProps}
      className={`flex h-10 flex-col items-center justify-center bg-success px-5 text-sm leading-none cursor-pointer sm:h-12 sm:px-10 ${className ?? ""}`}
    >
      {children}
    </button>
  )
}
