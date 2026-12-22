-- Posicionamento: chão, teto, parede e superfícies inclinadas.
--
-- REGRAS (preservadas de src/prism.rs):
--  * Placement.Floor: as faces TRIANGULARES da Cell apontam no eixo Y. O prisma
--    tem a altura inteira do Block, então chão e teto têm a mesma geometria.
--  * Placement.Wall: as faces triangulares apontam nos eixos X ou Z.
--  * O posicionamento é decidido SOMENTE pelo eixo das faces triangulares,
--    nunca pela aparência da superfície inclinada: uma Cell de chão tem a
--    hipotenusa vertical (diagonal a 45 graus em XZ) e uma Cell de parede tem a
--    hipotenusa inclinada.
--  * Hipotenusa: face interior ao Block (seu plano passa pelo centro). Sua
--    normal exterior aponta SEMPRE para dentro da geometria, em direção à Cell
--    complementar, nunca para fora do Block.
--
-- Superfícies das Cells de parede (hipotenusa inclinada a 45 graus):
--  * "Ramp": hipotenusa voltada para cima (n.y > 0): superfície caminhável.
--  * "InvertedWedge": hipotenusa voltada para baixo (n.y < 0): cunha invertida.
-- Cells de chão têm a superfície "VerticalDiagonal" (parede diagonal vertical).

local Prism = require("./prism")
local Faces = require("./faces")
local Rotations = require("./rotations")
local Cells = require("./cells")

local Placement = {}

-- Chão/teto (triângulos em Y) ou parede (triângulos laterais, X ou Z).
-- Só X, Y ou Z são aceitos: qualquer outro eixo é erro, nunca "Wall".
function Placement.of(cell: Cells.Cell): string
	local axis = Cells.triangleAxis(cell)
	assert(Prism.isAxis(axis), "eixo triangular inválido: " .. tostring(axis))
	if axis == Prism.Axis.Y then
		return Prism.Placement.Floor
	end
	return Prism.Placement.Wall
end

function Placement.ofOrientation(kind: string, rotation: Rotations.Rotation): string
	return Placement.of(Cells.new(kind, rotation))
end

-- A normal da hipotenusa aponta para a Cell complementar (para dentro do
-- Block)? Confere, de forma exata: o plano passa pelo centro; a complementar
-- fica inteira do lado da normal; a própria Cell, do lado oposto.
function Placement.hypotenuseFacesComplement(cell: Cells.Cell): boolean
	local h = Cells.hypotenuse(cell)
	if Prism.isZero(h.normal) then
		return false
	end
	local origin = h.vertices[1]
	if Prism.dot(h.normal, Prism.sub(Prism.CENTER_POINT, origin)) ~= 0 then
		return false
	end
	-- A complementar fica do lado da normal e a própria Cell do lado oposto, e
	-- cada uma tem ao menos um vértice estritamente fora do plano (volume real).
	local complementStrict = false
	for _, u in ipairs(Cells.vertices(Cells.complement(cell))) do
		local side = Prism.dot(h.normal, Prism.sub(u, origin))
		if side < 0 then
			return false
		elseif side > 0 then
			complementStrict = true
		end
	end
	local ownStrict = false
	for _, u in ipairs(Cells.vertices(cell)) do
		local side = Prism.dot(h.normal, Prism.sub(u, origin))
		if side > 0 then
			return false
		elseif side < 0 then
			ownStrict = true
		end
	end
	return complementStrict and ownStrict
end

-- Papel da superfície da hipotenusa: "VerticalDiagonal", "Ramp" ou "InvertedWedge".
function Placement.surfaceRole(cell: Cells.Cell): string
	local h = Cells.hypotenuse(cell)
	if Faces.surfaceKind(h) == "VerticalDiagonal" then
		return "VerticalDiagonal"
	elseif h.normal.y > 0 then
		return "Ramp"
	end
	return "InvertedWedge"
end

-- Em uma rampa, direção horizontal em que a superfície sobe (vetor de eixo,
-- oposto à parte horizontal da normal); nil se a Cell não for uma rampa.
function Placement.rampRiseDirection(cell: Cells.Cell): Prism.Vec3?
	if Placement.surfaceRole(cell) ~= "Ramp" then
		return nil
	end
	local n = Cells.hypotenuse(cell).normal
	return Prism.vec(0 - n.x, 0, 0 - n.z)
end

export type Description = {
	placement: string,
	triangleAxis: string,
	surfaceRole: string,
	walkable: boolean, -- só a hipotenusa; topos planos usam Faces.isWalkable
	hypotenuseNormal: Prism.Vec3,
}

function Placement.describe(cell: Cells.Cell): Description
	local h = Cells.hypotenuse(cell)
	return {
		placement = Placement.of(cell),
		triangleAxis = Cells.triangleAxis(cell),
		surfaceRole = Placement.surfaceRole(cell),
		walkable = Faces.isWalkable(h),
		hypotenuseNormal = h.normal,
	}
end

-- Orientações distintas com o posicionamento dado (4 de chão, 8 de parede).
-- Sem argumento, devolve as 12, na ordem determinística.
function Placement.orientations(placement: string?): { Rotations.Orientation }
	assert(
		placement == nil or placement == Prism.Placement.Floor or placement == Prism.Placement.Wall,
		"posicionamento desconhecido: " .. tostring(placement)
	)
	local out = {}
	for _, entry in ipairs(Rotations.distinctOrientations()) do
		if placement == nil or Placement.ofOrientation(entry.kind, entry.rotation) == placement then
			out[#out + 1] = entry
		end
	end
	return out
end

-- As duas Cells complementares de um Block cuja divisão tem triângulos no eixo
-- dado: "Y" = chão/teto; "X" ou "Z" = parede. Cada item é { kind, rotation }
-- canônico (uma só representação por geometria).
function Placement.blockCells(axis: string): { Rotations.Orientation }
	assert(Prism.isAxis(axis), "eixo inválido: " .. tostring(axis))
	for _, entry in ipairs(Rotations.distinctOrientations()) do
		local cell = Cells.new(entry.kind, entry.rotation)
		if Cells.triangleAxis(cell) == axis then
			local other = Cells.complementKind(entry.kind)
			return {
				Rotations.canonicalOrientation(entry.kind, entry.rotation),
				Rotations.canonicalOrientation(other, entry.rotation),
			}
		end
	end
	error("eixo sem divisão de Block: " .. tostring(axis))
end

-- Vértices da Cell em unidades de mundo, quando ela ocupa o Block `block`
-- (coordenadas inteiras de Block).
function Placement.worldVertices(cell: Cells.Cell, block: Prism.Vec3): { Prism.Vec3 }
	local out = {}
	for i, u in ipairs(Cells.vertices(cell)) do
		out[i] = Prism.toWorld(block, u)
	end
	return out
end

return Placement
