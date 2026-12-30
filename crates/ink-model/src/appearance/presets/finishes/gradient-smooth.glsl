void main() {
    gl_FragColor = vec4(lightBand(positionAt(gl_FragCoord.xy)), 1.0);
}
