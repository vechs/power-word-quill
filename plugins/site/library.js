const bar = document.querySelector('.bar')
const input = bar.querySelector('input')
const buttons = bar.querySelectorAll('button')
const cards = document.querySelectorAll('article')
const statusLine = document.querySelector('[role=status]')

function filter(selected) {
    const query = input.value.trim().toLowerCase()
    for (const button of buttons) button.setAttribute('aria-pressed', String(button === selected))
    let count = 0
    for (const card of cards) {
        const matches = ['All', card.dataset.kind].includes(selected.textContent)
        const text = [...card.querySelectorAll('h2,small,article > p')].map(el => el.textContent).join(' ')
        card.hidden = !matches || !text.toLowerCase().includes(query)
        if (!card.hidden) count++
    }
    statusLine.textContent = count ? count + (count === 1 ? ' plugin' : ' plugins') : 'No matches. Try another search or choose All.'
}

for (const button of buttons) button.addEventListener('click', () => filter(button))
input.addEventListener('input', () => filter(bar.querySelector('[aria-pressed=true]')))
bar.hidden = false
filter(buttons[0])
