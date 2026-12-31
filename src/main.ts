import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import Quick from './Quick.svelte'
import Token from './Token.svelte'

const page = { '#quick': Quick, '#token': Token }[location.hash] ?? App
mount(page, { target: document.getElementById('app')! })
