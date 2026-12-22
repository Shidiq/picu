import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import Quick from './Quick.svelte'

const page = location.hash === '#quick' ? Quick : App
mount(page, { target: document.getElementById('app')! })
