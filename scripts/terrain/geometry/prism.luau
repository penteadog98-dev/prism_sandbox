-- Regras geométricas Prism e conversões exatas de unidades.
--
-- Base de todos os módulos de scripts/terrain/geometry/ (não depende de nenhum).
--
-- CONVENÇÕES MATEMÁTICAS
--  * Unidade interna = 1/16 de metro. Block = 16 x 16 x 16 unidades (1 m^3).
--  * Sistema destro com Y para cima (o mesmo do motor). Coordenadas inteiras.
--  * Block local = [0,16]^3, centro (8,8,8).
--  * Vetores/pontos: { x = , y = , z = }. São imutáveis por convenção: toda
--    função devolve uma tabela nova e nunca altera os argumentos.
--  * Matrizes 3x3 em linhas: { {m11,m12,m13}, {m21,m22,m23}, {m31,m32,m33} };
--    v' = M * v (vetor coluna).
--  * Normais são vetores inteiros NÃO normalizados: faces alinhadas aos eixos
--    têm módulo 1 e faces diagonais têm módulo raiz de 2.
--  * Divisão de Block: plano diagonal f(p) = x - z. A = { f >= 0 }, B = { f <= 0 }.
--  * Dependências: os módulos usam require("./nome"), resolvido pelo loader.

local Prism = {}

export type Vec3 = { x: number, y: number, z: number }
export type Mat3 = { { number } }

-- ---------------------------------------------------------------------------
-- Constantes e enumerações
-- ---------------------------------------------------------------------------

Prism.BLOCK_UNITS = 16
Prism.UNITS_PER_METER = 16
Prism.BLOCK_VOLUME = 16 * 16 * 16
Prism.CENTER = 8

Prism.Axis = table.freeze({ X = "X", Y = "Y", Z = "Z" })
Prism.CellKind = table.freeze({ A = "A", B = "B" })
-- Papel de uma face dentro de uma Cell triangular.
Prism.FaceKind = table.freeze({ Triangle = "Triangle", Square = "Square", Hypotenuse = "Hypotenuse" })
Prism.Placement = table.freeze({ Floor = "Floor", Wall = "Wall" })

-- ---------------------------------------------------------------------------
-- Álgebra vetorial inteira exata
-- ---------------------------------------------------------------------------

function Prism.vec(x: number, y: number, z: number): Vec3
	return { x = x, y = y, z = z }
end

Prism.CENTER_POINT = table.freeze(Prism.vec(8, 8, 8))

function Prism.add(a: Vec3, b: Vec3): Vec3
	return { x = a.x + b.x, y = a.y + b.y, z = a.z + b.z }
end

function Prism.sub(a: Vec3, b: Vec3): Vec3
	return { x = a.x - b.x, y = a.y - b.y, z = a.z - b.z }
end

function Prism.neg(a: Vec3): Vec3
	return { x = 0 - a.x, y = 0 - a.y, z = 0 - a.z }
end

function Prism.scale(a: Vec3, k: number): Vec3
	return { x = a.x * k, y = a.y * k, z = a.z * k }
end

function Prism.dot(a: Vec3, b: Vec3): number
	return a.x * b.x + a.y * b.y + a.z * b.z
end

function Prism.cross(a: Vec3, b: Vec3): Vec3
	return {
		x = a.y * b.z - a.z * b.y,
		y = a.z * b.x - a.x * b.z,
		z = a.x * b.y - a.y * b.x,
	}
end

function Prism.equals(a: Vec3, b: Vec3): boolean
	return a.x == b.x and a.y == b.y and a.z == b.z
end

function Prism.isZero(a: Vec3): boolean
	return a.x == 0 and a.y == 0 and a.z == 0
end

function Prism.lengthSquared(a: Vec3): number
	return a.x * a.x + a.y * a.y + a.z * a.z
end

-- Paralelos (inclui sentidos opostos). Vetor nulo não é paralelo a nada.
function Prism.areParallel(a: Vec3, b: Vec3): boolean
	return not Prism.isZero(a) and not Prism.isZero(b) and Prism.isZero(Prism.cross(a, b))
end

-- Paralelos e de mesmo sentido.
function Prism.sameDirection(a: Vec3, b: Vec3): boolean
	return Prism.areParallel(a, b) and Prism.dot(a, b) > 0
end

-- O nome é exatamente "X", "Y" ou "Z"?
function Prism.isAxis(axis: any): boolean
	return axis == "X" or axis == "Y" or axis == "Z"
end

-- Número finito (rejeita NaN, +inf e -inf).
local function isFinite(n: any): boolean
	return type(n) == "number" and n == n and n ~= math.huge and n ~= -math.huge
end

-- Componente por nome de eixo; qualquer outro nome é erro explícito.
function Prism.component(v: Vec3, axis: string): number
	if axis == "X" then
		return v.x
	elseif axis == "Y" then
		return v.y
	elseif axis == "Z" then
		return v.z
	end
	error("eixo inválido: " .. tostring(axis))
end

-- Eixo quando o vetor é alinhado a exatamente um eixo; nil caso contrário.
function Prism.axisOf(v: Vec3): string?
	local nx, ny, nz = v.x ~= 0, v.y ~= 0, v.z ~= 0
	if nx and not ny and not nz then
		return "X"
	elseif ny and not nx and not nz then
		return "Y"
	elseif nz and not nx and not ny then
		return "Z"
	end
	return nil
end

-- "%d" truncaria frações (0.5 viraria "0") e colidiria chaves distintas.
-- n % 1 == 0 é falso para frações, infinitos e NaN.
local function assertInteger(n: number)
	assert(n % 1 == 0, "componente não inteiro em chave geométrica")
end

-- Chave textual determinística (o "+ 0" normaliza -0 para 0).
function Prism.key(v: Vec3): string
	assertInteger(v.x)
	assertInteger(v.y)
	assertInteger(v.z)
	return string.format("%d,%d,%d", v.x + 0, v.y + 0, v.z + 0)
end

-- Ordem lexicográfica (x, y, z): -1, 0 ou 1.
function Prism.compare(a: Vec3, b: Vec3): number
	if a.x ~= b.x then
		return a.x < b.x and -1 or 1
	elseif a.y ~= b.y then
		return a.y < b.y and -1 or 1
	elseif a.z ~= b.z then
		return a.z < b.z and -1 or 1
	end
	return 0
end

function Prism.sortedPoints(points: { Vec3 }): { Vec3 }
	local copy = table.clone(points)
	table.sort(copy, function(a, b)
		return Prism.compare(a, b) < 0
	end)
	return copy
end

-- Chave de um conjunto de pontos, independente da ordem.
function Prism.setKey(points: { Vec3 }): string
	local keys = {}
	for i, p in ipairs(Prism.sortedPoints(points)) do
		keys[i] = Prism.key(p)
	end
	return table.concat(keys, ";")
end

-- ---------------------------------------------------------------------------
-- Matrizes 3x3 inteiras
-- ---------------------------------------------------------------------------

Prism.IDENTITY_MATRIX = table.freeze({
	table.freeze({ 1, 0, 0 }),
	table.freeze({ 0, 1, 0 }),
	table.freeze({ 0, 0, 1 }),
})

function Prism.matVec(m: Mat3, v: Vec3): Vec3
	return {
		x = m[1][1] * v.x + m[1][2] * v.y + m[1][3] * v.z,
		y = m[2][1] * v.x + m[2][2] * v.y + m[2][3] * v.z,
		z = m[3][1] * v.x + m[3][2] * v.y + m[3][3] * v.z,
	}
end

-- Produto a * b (aplica b primeiro, depois a).
function Prism.matMul(a: Mat3, b: Mat3): Mat3
	local out = {}
	for i = 1, 3 do
		out[i] = {}
		for j = 1, 3 do
			local sum = 0
			for k = 1, 3 do
				sum += a[i][k] * b[k][j]
			end
			out[i][j] = sum
		end
	end
	return out
end

function Prism.matTranspose(m: Mat3): Mat3
	local out = {}
	for i = 1, 3 do
		out[i] = {}
		for j = 1, 3 do
			out[i][j] = m[j][i]
		end
	end
	return out
end

function Prism.matDet(m: Mat3): number
	return m[1][1] * (m[2][2] * m[3][3] - m[2][3] * m[3][2])
		- m[1][2] * (m[2][1] * m[3][3] - m[2][3] * m[3][1])
		+ m[1][3] * (m[2][1] * m[3][2] - m[2][2] * m[3][1])
end

function Prism.matEquals(a: Mat3, b: Mat3): boolean
	for i = 1, 3 do
		for j = 1, 3 do
			if a[i][j] ~= b[i][j] then
				return false
			end
		end
	end
	return true
end

function Prism.matKey(m: Mat3): string
	local parts = {}
	for i = 1, 3 do
		for j = 1, 3 do
			assertInteger(m[i][j])
			parts[#parts + 1] = string.format("%d", m[i][j] + 0)
		end
	end
	return table.concat(parts, ",")
end

-- Gira um ponto em torno de `center` (padrão: centro do Block, (8,8,8)).
function Prism.rotatePoint(m: Mat3, p: Vec3, center: Vec3?): Vec3
	local c = center or Prism.CENTER_POINT
	return Prism.add(Prism.matVec(m, Prism.sub(p, c)), c)
end

-- ---------------------------------------------------------------------------
-- Unidades, Blocks e coordenadas
-- ---------------------------------------------------------------------------

-- Conversão exata: múltiplos de 1/16 são representáveis sem erro em ponto flutuante.
function Prism.unitsToMeters(units: number): number
	return units / Prism.UNITS_PER_METER
end

-- Metros -> unidades internas. nil se a entrada não for finita ou não
-- corresponder a um múltiplo exato de 1/16 m.
function Prism.metersToUnits(meters: number): number?
	if not isFinite(meters) then
		return nil
	end
	local units = meters * Prism.UNITS_PER_METER
	if not isFinite(units) then
		return nil
	end
	if units % 1 == 0 then
		return units
	end
	return nil
end

-- Divisão inteira com arredondamento para baixo (correta para negativos).
-- Rejeita operandos inválidos e quocientes que transbordem para infinito.
function Prism.floorDiv(a: number, b: number): number
	assert(isFinite(a), "dividendo não finito")
	assert(isFinite(b) and b ~= 0, "divisor inválido (zero ou não finito)")
	local quotient = a / b
	assert(isFinite(quotient), "quociente não finito")
	return math.floor(quotient)
end

-- Block (coordenadas inteiras de Block) que contém o ponto em unidades.
-- Convenção semiaberta [0,16): pontos de fronteira pertencem ao Block de maior índice.
function Prism.blockOf(p: Vec3): Vec3
	local s = Prism.BLOCK_UNITS
	return { x = Prism.floorDiv(p.x, s), y = Prism.floorDiv(p.y, s), z = Prism.floorDiv(p.z, s) }
end

-- Origem do Block (canto mínimo), em unidades.
function Prism.blockOrigin(block: Vec3): Vec3
	return Prism.scale(block, Prism.BLOCK_UNITS)
end

-- Ponto em unidades -> coordenadas locais do seu Block, em [0,15].
function Prism.localOf(p: Vec3): Vec3
	return Prism.sub(p, Prism.blockOrigin(Prism.blockOf(p)))
end

-- Ponto local de um Block -> ponto em unidades de mundo.
function Prism.toWorld(block: Vec3, localPoint: Vec3): Vec3
	return Prism.add(Prism.blockOrigin(block), localPoint)
end

-- A escala (unidades por unidade interna) deve ser positiva e finita.
local function assertScale(scale: number)
	assert(isFinite(scale) and scale > 0, "escala deve ser positiva e finita")
end

-- `p` (em unidades de 1/scale) está no Block fechado [0,16]^3?
function Prism.blockContainsScaled(p: Vec3, scale: number): boolean
	assertScale(scale)
	local max = Prism.BLOCK_UNITS * scale
	assert(isFinite(max), "limite da escala não finito")
	return p.x >= 0 and p.x <= max and p.y >= 0 and p.y <= max and p.z >= 0 and p.z <= max
end

-- `p` (em unidades de 1/scale) está no interior aberto do Block?
function Prism.blockStrictlyContainsScaled(p: Vec3, scale: number): boolean
	assertScale(scale)
	local max = Prism.BLOCK_UNITS * scale
	assert(isFinite(max), "limite da escala não finito")
	return p.x > 0 and p.x < max and p.y > 0 and p.y < max and p.z > 0 and p.z < max
end

-- Função do plano diagonal: 0 na diagonal, positiva no lado de A, negativa no de B.
function Prism.diagonalPlane(p: Vec3): number
	return p.x - p.z
end

return Prism
