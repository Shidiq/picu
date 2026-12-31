<script lang="ts">
  /** Pulling the list down with a finger, and the ring that shows it. The Mac sends no touches, so there it does nothing. */
  let { list, top, onpull }: { list?: HTMLElement; top: number; onpull: () => Promise<unknown> } = $props()

  /** How far the ring has to come down, in px. The finger moves twice as far. */
  const FAR = 56
  let pulled = $state(0)
  let busy = $state(false)

  async function release() {
    if (pulled < FAR) return void (pulled = 0)
    busy = true
    await onpull()
    busy = false
    pulled = 0
  }

  $effect(() => {
    const target = list
    if (!target) return
    let start: Touch | null = null
    let ours = false

    const begin = (event: TouchEvent) => {
      const free = event.touches.length === 1 && target.scrollTop <= 0 && !busy
      start = free ? event.touches[0]! : null
      ours = false
      // A second finger ends the pull.
      if (!busy) pulled = 0
    }
    const move = (event: TouchEvent) => {
      if (!start) return
      const finger = event.touches[0]!
      const down = finger.clientY - start.clientY
      // The first movement decides. Up, sideways, or already scrolling: it belongs to the list.
      if (!ours && (!event.cancelable || down <= Math.abs(finger.clientX - start.clientX))) return void (start = null)
      ours = true
      event.preventDefault()
      pulled = Math.min(Math.max(down / 2, 0), FAR + 16)
    }
    const end = () => {
      if (ours) release()
      start = null
      ours = false
    }
    const cancel = () => {
      if (ours) pulled = 0
      start = null
      ours = false
    }

    target.addEventListener('touchstart', begin, { passive: true })
    target.addEventListener('touchmove', move, { passive: false })
    target.addEventListener('touchend', end)
    target.addEventListener('touchcancel', cancel)
    return () => {
      target.removeEventListener('touchstart', begin)
      target.removeEventListener('touchmove', move)
      target.removeEventListener('touchend', end)
      target.removeEventListener('touchcancel', cancel)
    }
  })
</script>

<div class="pull" role="status" style:top="{top}px">
  {#if busy || pulled}
    <span class={{ busy, ready: pulled >= FAR }} style:transform="translateY({busy ? 12 : pulled - 40}px)">
      <svg viewBox="0 0 20 20" role="img" aria-label={busy ? 'Menyinkronkan' : 'Tarik untuk menyinkronkan'}>
        <circle cx="10" cy="10" r="7" pathLength="100" stroke-dasharray="{busy ? 70 : Math.min(pulled / FAR, 1) * 85} 100" />
      </svg>
    </span>
  {/if}
</div>

<style>
  /* Under the bar and over the list. */
  .pull {
    position: absolute;
    z-index: 1;
    left: 0;
    right: 0;
    height: 72px;
    overflow: hidden;
    pointer-events: none;
  }

  span {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    margin: 0 auto;
    color: var(--muted);
    background: var(--sheet);
    border-radius: 50%;
    box-shadow: var(--card);
  }

  .ready,
  .busy {
    color: var(--accent);
  }

  svg {
    width: 20px;
    height: 20px;
    transform: rotate(-90deg);
  }

  circle {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }

  .busy svg {
    animation: turn 800ms linear infinite;
  }

  @keyframes turn {
    from {
      transform: rotate(-90deg);
    }
    to {
      transform: rotate(270deg);
    }
  }
</style>
