type CharacterTitleProps = {
  characterName: string
  avatar?: string | null
}

export default function CharacterTitle({ characterName, avatar }: CharacterTitleProps) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      {/* Avatar */}
      <div className="size-[clamp(3rem,4vw,4rem)] shrink-0 overflow-hidden rounded-full border border-border-panel">
        {avatar ? (
          <img src={avatar} alt={characterName} className="h-full w-full object-cover" />
        ) : (
          <div className="h-full w-full bg-muted" />
        )}
      </div>

      {/* Character title */}
      <div className="min-w-0 flex flex-col">
        <h2 className="font-serif text-lg leading-none sm:text-xl lg:text-2xl">Character Sheet</h2>

        <p className="mt-1 font-serif text-base leading-none sm:text-lg">[{characterName}]</p>
      </div>
    </div>
  )
}
