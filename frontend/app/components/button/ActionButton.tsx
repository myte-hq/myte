/**
 * A big ass button for important user action.
 */
export default function ActionButton({ children, ...buttonProps }: React.ComponentProps<"button">) {
  return (
    <button
      {...buttonProps}
      className="flex flex-col items-center justify-center h-12 px-16 bg-success cursor-pointer leading-none"
    >
      {children}
    </button>
  )
}
